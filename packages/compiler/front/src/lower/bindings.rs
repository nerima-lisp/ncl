//! Lexical binding and call-form lowering for the IR v2 path.

use std::collections::BTreeSet;

use ncl_ir::{
    Constant, Convert, FunctionId, HandlerKind, HandlerRegion, HandlerRegionId, OpKind, Terminator,
    Ty, ValueId,
};

use crate::ast::Expr;
use crate::symbols::SymbolRef;

use super::super::capture;
use super::super::env::{FunctionEntry, Slot};
use super::super::error::LowerError;
use super::super::function::FunctionLowerer;
use super::Context;
use super::analysis::lambda_mentions_exit;
use super::lambda_entry::open_lambda;
use super::params::bind_captures;

type RecursiveCaptures = (Vec<(SymbolRef, Slot)>, Vec<SymbolRef>);

impl Context<'_> {
    pub(super) fn lower_progv(
        &mut self,
        f: &mut FunctionLowerer,
        symbols: &Expr,
        values: &Expr,
        body: &[Expr],
    ) -> Result<ValueId, LowerError> {
        let symbols = self.lower_expr(f, symbols)?;
        if f.is_terminated() {
            return Ok(symbols);
        }
        let values = self.lower_expr(f, values)?;
        if f.is_terminated() {
            return Ok(values);
        }
        let result = f.fresh_value();
        let region_id = HandlerRegionId(self.next_region);
        self.next_region += 1;
        let first_new_region = self.regions.len();
        let start = self.enter(f, region_id)?;
        let first_new_block = self.blocks.len();
        let value = self.lower_body(f, body)?;
        let protected = self.protected_blocks(f, start, first_new_block, first_new_region);
        let body_end = f.current_block();
        let normal_path = !f.is_terminated();
        let merge = self.block(f, vec![(Ty::Word, result)]);
        if normal_path {
            f.position(body_end)?;
            self.leave(f, region_id)?;
            f.terminate(Terminator::Jump {
                target: merge,
                args: vec![value],
            })?;
        }
        let handler = self.block(f, Vec::new());
        self.leave(f, region_id)?;
        let restored_value = f.nil()?;
        f.terminate(Terminator::Return {
            values: vec![restored_value],
        })?;
        self.regions.push(HandlerRegion {
            id: region_id,
            kind: HandlerKind::Progv,
            protected,
            handler,
            cleanup: None,
            catch_tag: None,
            binding_targets: vec![symbols, values],
            depth: 0,
            parent: None,
        });
        f.enter_join(merge)?;
        Ok(result)
    }

    pub(super) fn lower_setq(
        &mut self,
        f: &mut FunctionLowerer,
        pairs: &[(SymbolRef, Expr)],
    ) -> Result<ValueId, LowerError> {
        let mut last = None;
        for (name, form) in pairs {
            let value = self.lower_expr(f, form)?;
            if f.is_terminated() {
                return Ok(value);
            }
            match f.env().lookup_variable(name) {
                Some(Slot::Cell(cell)) => f.none(OpKind::StoreField {
                    object: cell,
                    field: 0,
                    value,
                })?,
                Some(Slot::Value(_)) => {
                    f.env().rebind_variable(name, Slot::Value(value));
                }
                None => {
                    let symbol = f.symbol(name)?;
                    f.none(OpKind::StoreField {
                        object: symbol,
                        field: u32::try_from(ncl_object::symbol_offset::VALUE).map_err(|_| {
                            LowerError::Ir {
                                detail: "symbol value offset does not fit u32".to_owned(),
                            }
                        })?,
                        value,
                    })?;
                }
            }
            self.publish_single_value(f)?;
            last = Some(value);
        }
        last.map_or_else(|| f.nil(), Ok)
    }

    /// Lower a form that yields exactly one value.
    pub(super) fn lower_single_value(
        &mut self,
        f: &mut FunctionLowerer,
        form: &Expr,
    ) -> Result<ValueId, LowerError> {
        let value = self.lower_expr(f, form)?;
        self.publish_single_value(f)?;
        Ok(value)
    }

    /// Reset the published value count to one.
    pub(super) fn publish_single_value(&self, f: &mut FunctionLowerer) -> Result<(), LowerError> {
        if self.preserve_multiple_values && !f.is_terminated() {
            let nil = f.nil()?;
            f.none(OpKind::SetMultipleValues { values: vec![nil] })?;
        }
        Ok(())
    }

    pub(super) fn lower_multiple_value_call(
        &mut self,
        f: &mut FunctionLowerer,
        function: &Expr,
        arguments: &[Expr],
    ) -> Result<ValueId, LowerError> {
        let callee = self.lower_expr(f, function)?;
        if f.is_terminated() {
            return Ok(callee);
        }
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let primary = self.lower_expr(f, argument)?;
            if f.is_terminated() {
                return Ok(primary);
            }
            values.push(Self::capture_multiple_values(f, primary)?);
        }
        let helper = f.symbol(&SymbolRef::interned("NCL-EXT", "MULTIPLE-VALUE-CALL-LIST"))?;
        let helper = f.one(
            OpKind::LoadField {
                object: helper,
                field: u32::try_from(ncl_object::symbol_offset::FUNCTION).map_err(|_| {
                    LowerError::Ir {
                        detail: "function symbol offset does not fit u32".to_owned(),
                    }
                })?,
            },
            Ty::Word,
        )?;
        values.insert(0, callee);
        let raw_argc = f.fixnum(i64::try_from(values.len()).map_err(|_| LowerError::Ir {
            detail: "argument count does not fit i64".to_owned(),
        })?)?;
        let argc = f.one(
            OpKind::Convert {
                op: Convert::I64ToWord,
                value: raw_argc,
            },
            Ty::Word,
        )?;
        let mut call_args = vec![argc];
        call_args.extend(values);
        f.safepoint()?;
        f.one(
            OpKind::CallClosure {
                closure: helper,
                args: call_args,
                named_symbol: None,
            },
            Ty::Word,
        )
    }

    pub(super) fn capture_multiple_values(
        f: &mut FunctionLowerer,
        primary: ValueId,
    ) -> Result<ValueId, LowerError> {
        let helper = f.symbol(&SymbolRef::interned("NCL-EXT", "CAPTURE-MULTIPLE-VALUES"))?;
        let helper = f.one(
            OpKind::LoadField {
                object: helper,
                field: u32::try_from(ncl_object::symbol_offset::FUNCTION).map_err(|_| {
                    LowerError::Ir {
                        detail: "function symbol offset does not fit u32".to_owned(),
                    }
                })?,
            },
            Ty::Word,
        )?;
        let argc = f.fixnum(1)?;
        let argc = f.one(
            OpKind::Convert {
                op: Convert::I64ToWord,
                value: argc,
            },
            Ty::Word,
        )?;
        f.safepoint()?;
        f.one(
            OpKind::CallClosure {
                closure: helper,
                args: vec![argc, primary],
                named_symbol: None,
            },
            Ty::Word,
        )
    }

    pub(super) fn restore_multiple_values(
        f: &mut FunctionLowerer,
        values: ValueId,
    ) -> Result<ValueId, LowerError> {
        let name = SymbolRef::interned("COMMON-LISP", "VALUES-LIST");
        let symbol = f.symbol(&name)?;
        let function = f.one(
            OpKind::LoadField {
                object: symbol,
                field: u32::try_from(ncl_object::symbol_offset::FUNCTION).map_err(|_| {
                    LowerError::Ir {
                        detail: "function symbol offset does not fit u32".to_owned(),
                    }
                })?,
            },
            Ty::Word,
        )?;
        let raw_argc = f.fixnum(1)?;
        let argc = f.one(
            OpKind::Convert {
                op: Convert::I64ToWord,
                value: raw_argc,
            },
            Ty::Word,
        )?;
        f.safepoint()?;
        f.one(
            OpKind::CallClosure {
                closure: function,
                args: vec![argc, values],
                named_symbol: Some(symbol),
            },
            Ty::Word,
        )
    }

    pub(super) fn lower_local_functions(
        &mut self,
        f: &mut FunctionLowerer,
        definitions: &[crate::ast::LocalFunction],
        specials: &[SymbolRef],
        body: &[Expr],
        recursive: bool,
    ) -> Result<ValueId, LowerError> {
        f.env().push();
        if recursive {
            return self.lower_recursive_functions(f, definitions, specials, body);
        }
        let mut entries = Vec::with_capacity(definitions.len());
        for definition in definitions {
            entries.push(FunctionEntry {
                name: definition.name.clone(),
                callee: self.lower_lambda_value(f, &definition.lambda)?,
            });
        }
        for entry in entries {
            f.env().bind_function(entry);
        }
        let value = self.lower_body_declaring(f, specials, body)?;
        f.env().pop();
        Ok(value)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "keeps recursive closure construction together"
    )]
    fn lower_recursive_functions(
        &mut self,
        f: &mut FunctionLowerer,
        definitions: &[crate::ast::LocalFunction],
        specials: &[SymbolRef],
        body: &[Expr],
    ) -> Result<ValueId, LowerError> {
        let ids = definitions
            .iter()
            .map(|_| self.module.fresh_function())
            .collect::<Vec<FunctionId>>();
        let (variable_captures, function_captures) = self.recursive_captures(f, definitions);
        for (definition, id) in definitions.iter().zip(ids.iter().copied()) {
            let mut nested = open_lambda(id, &definition.lambda.lambda_list)?;
            bind_captures(&mut nested, &variable_captures)?;
            for (index, name) in function_captures.iter().enumerate() {
                let value = nested.one(
                    OpKind::LoadCapture {
                        index: u8::try_from(variable_captures.len() + index).map_err(|_| {
                            LowerError::Ir {
                                detail: "function capture index does not fit u8".to_owned(),
                            }
                        })?,
                    },
                    Ty::Word,
                )?;
                nested.env().bind_function(FunctionEntry {
                    name: name.clone(),
                    callee: value,
                });
            }
            let referenced = capture::free_names(&definition.lambda).functions;
            for (target, target_id) in definitions.iter().zip(ids.iter().copied()) {
                if target_id == id {
                    let callee = nested.one(OpKind::LoadFunctionObject, Ty::Word)?;
                    nested.env().bind_function(FunctionEntry {
                        name: target.name.clone(),
                        callee,
                    });
                    continue;
                }
                if !referenced.contains(&target.name) {
                    let undefined = nested.fresh_value();
                    nested.env().bind_function(FunctionEntry {
                        name: target.name.clone(),
                        callee: undefined,
                    });
                    continue;
                }
                let mut capture_values = variable_captures
                    .iter()
                    .map(|(name, _slot)| match nested.env().lookup_variable(name) {
                        Some(Slot::Value(value)) => Ok(value),
                        Some(Slot::Cell(cell)) => Ok(cell),
                        None => Err(LowerError::Ir {
                            detail: format!("recursive function capture is unavailable: {name}"),
                        }),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                capture_values.extend(
                    function_captures
                        .iter()
                        .map(|name| {
                            nested
                                .env()
                                .lookup_function(name)
                                .map(|entry| entry.callee)
                                .ok_or_else(|| LowerError::Ir {
                                    detail: format!(
                                        "recursive function capture is unavailable: {name}"
                                    ),
                                })
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                );
                let entry = nested.word_constant(Constant::FunctionEntry(target_id))?;
                let closure = nested.one(
                    OpKind::MakeClosure {
                        entry,
                        captures: capture_values,
                    },
                    Ty::Word,
                )?;
                nested.env().bind_function(FunctionEntry {
                    name: target.name.clone(),
                    callee: closure,
                });
            }
            let inherited_facts = self.lexical_facts.clone();
            let mut child = Context::with_targets(
                self.module,
                self.targets.clone(),
                self.preserve_multiple_values,
                self.stack_limit,
            );
            child.lexical_facts = inherited_facts;
            child.lower_lambda_body(&mut nested, &definition.lambda)?;
            let mut function = nested.into_function();
            function.handler_regions = child.regions;
            child.module.push_function(function);

            let entry = f.word_constant(Constant::FunctionEntry(id))?;
            let mut capture_values = variable_captures
                .iter()
                .map(|(_, slot)| match slot {
                    Slot::Value(value) => Ok(*value),
                    Slot::Cell(cell) => Ok(*cell),
                })
                .collect::<Result<Vec<_>, LowerError>>()?;
            capture_values.extend(
                function_captures
                    .iter()
                    .map(|name| {
                        f.env()
                            .lookup_function(name)
                            .map(|entry| entry.callee)
                            .ok_or_else(|| LowerError::Ir {
                                detail: format!(
                                    "recursive function capture is unavailable: {name}"
                                ),
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            );
            let closure = f.one(
                OpKind::MakeClosure {
                    entry,
                    captures: capture_values,
                },
                Ty::Word,
            )?;
            f.env().bind_function(FunctionEntry {
                name: definition.name.clone(),
                callee: closure,
            });
        }
        let value = self.lower_body_declaring(f, specials, body)?;
        f.env().pop();
        Ok(value)
    }

    fn recursive_captures(
        &self,
        f: &mut FunctionLowerer,
        definitions: &[crate::ast::LocalFunction],
    ) -> RecursiveCaptures {
        let local_names = definitions
            .iter()
            .map(|definition| definition.name.clone())
            .collect::<BTreeSet<_>>();
        let mut variable_names = BTreeSet::new();
        let mut function_names = BTreeSet::new();
        for definition in definitions {
            let free_names = capture::free_names(&definition.lambda);
            variable_names.extend(free_names.variables);
            function_names.extend(free_names.functions);
            for target in &self.targets {
                if lambda_mentions_exit(&definition.lambda, &target.name) {
                    variable_names.insert(target.capture.clone());
                }
            }
        }
        let variable_captures = variable_names
            .into_iter()
            .filter_map(|name| f.env().lookup_variable(&name).map(|slot| (name, slot)))
            .collect::<Vec<_>>();
        let function_captures = function_names
            .into_iter()
            .filter(|name| !local_names.contains(name) && f.env().lookup_function(name).is_some())
            .collect::<Vec<_>>();
        (variable_captures, function_captures)
    }
}
