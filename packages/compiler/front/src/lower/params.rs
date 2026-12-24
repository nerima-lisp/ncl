//! Lambda parameter and capture binding for the IR v2 path.

use ncl_ir::{Compare, Constant, Convert, OpKind, Param, Terminator, Ty, ValueId};

use crate::ast::LambdaExpr;
use crate::lambda_list::{LambdaList, ParamName};
use crate::symbols::SymbolRef;

use super::super::capture;
use super::super::env::{FunctionEntry, Slot};
use super::super::error::LowerError;
use super::super::function::FunctionLowerer;
use super::Context;
use super::dynamic_binding::{DynamicBinding, special_names};

/// How the parameters of one lambda are being bound.
struct Parameters {
    analysis: capture::Analysis,
    specials: Vec<SymbolRef>,
    /// The dynamic bindings of special parameters, outermost first.
    open: Vec<DynamicBinding>,
}

impl Context<'_> {
    /// Bind the parameters of `lambda` and lower its body into `f`, which was
    /// opened by [`open_lambda`](super::lambda_entry::open_lambda). A special
    /// parameter is dynamically bound as soon as it has its value, so a later
    /// initialization form sees it.
    pub(super) fn lower_lambda_body(
        &mut self,
        f: &mut FunctionLowerer,
        lambda: &LambdaExpr,
        self_name: Option<&SymbolRef>,
    ) -> Result<(), LowerError> {
        let list = &lambda.lambda_list;
        let mut parameters = Parameters {
            analysis: analyze_lambda(lambda),
            specials: special_names(&lambda.declarations),
            open: Vec::new(),
        };
        self.bind_required(f, list, 1, &mut parameters)?;
        if let Some(name) = self_name {
            let callee = f.one(OpKind::LoadFunctionObject, Ty::Word)?;
            f.env().bind_function(FunctionEntry {
                name: name.clone(),
                callee,
            });
        }
        self.bind_optional(f, list, 1, &mut parameters)?;
        self.bind_rest_and_keys(f, list, &mut parameters)?;
        self.bind_aux(f, list, &mut parameters)?;
        self.push_declarations(&lambda.declarations);
        let mut value = if f.is_terminated() {
            None
        } else {
            Some(self.lower_body_declaring(f, &parameters.specials, &lambda.body)?)
        };
        while let Some(binding) = parameters.open.pop() {
            let inner = match value {
                Some(inner) => inner,
                None => f.fresh_value(),
            };
            value = Some(self.close_dynamic_binding(f, binding, inner)?);
        }
        self.pop_declarations();
        match value.filter(|_| !f.is_terminated()) {
            Some(value) => f.return_value(value),
            None => Ok(()),
        }
    }

    fn bind_parameter(
        &mut self,
        f: &mut FunctionLowerer,
        name: &SymbolRef,
        value: ValueId,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        if parameters.specials.contains(name) {
            parameters
                .open
                .push(self.open_dynamic_binding(f, name, value)?);
            Ok(())
        } else {
            bind_let(f, name, value, &parameters.analysis)
        }
    }

    fn bind_required(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        base: usize,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        let names = list
            .required
            .iter()
            .map(param_name)
            .collect::<Result<Vec<_>, _>>()?;
        for (offset, name) in names.iter().enumerate() {
            let loaded = f.one(
                OpKind::LoadArg {
                    index: param_index(base + offset)?,
                },
                Ty::Word,
            )?;
            self.bind_parameter(f, name, loaded, parameters)?;
        }
        self.push_declarations_shadowing(&[], &names);
        Ok(())
    }

    fn bind_optional(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        base: usize,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        for (offset, optional) in list.optional.iter().enumerate() {
            let name = param_name(&optional.name)?;
            let argc_word = f.one(OpKind::LoadArg { index: 0 }, Ty::Word)?;
            let argc = f.one(
                OpKind::Convert {
                    op: Convert::WordToI64,
                    value: argc_word,
                },
                Ty::I64,
            )?;
            let threshold = f.fixnum(i64::try_from(list.required.len() + offset + 1).map_err(
                |_| LowerError::Ir {
                    detail: "optional parameter index does not fit i64".to_owned(),
                },
            )?)?;
            let present = f.one(
                OpKind::Compare {
                    op: Compare::Ge,
                    left: argc,
                    right: threshold,
                },
                Ty::Bool,
            )?;
            let branch = f.current_block();
            let value_slot = f.fresh_value();
            let flag_slot = f.fresh_value();
            let supplied = self.block(f, Vec::new());
            let default = self.block(f, Vec::new());
            let merge = self.block(f, vec![(Ty::Word, value_slot), (Ty::Word, flag_slot)]);
            f.position(branch)?;
            f.terminate(Terminator::Branch {
                condition: present,
                then_target: supplied,
                then_args: Vec::new(),
                else_target: default,
                else_args: Vec::new(),
            })?;
            f.position(default)?;
            let default_value = match optional.default.as_ref() {
                Some(form) => self.lower_expr(f, form)?,
                None => f.nil()?,
            };
            if !f.is_terminated() {
                let absent = f.nil()?;
                f.terminate(Terminator::Jump {
                    target: merge,
                    args: vec![default_value, absent],
                })?;
            }
            f.position(supplied)?;
            let parameter = param_index(base + list.required.len() + offset)?;
            let supplied_value = f.one(OpKind::LoadArg { index: parameter }, Ty::Word)?;
            let present_flag = f.word_constant(ncl_ir::Constant::T)?;
            f.terminate(Terminator::Jump {
                target: merge,
                args: vec![supplied_value, present_flag],
            })?;
            f.position(merge)?;
            let mut shadowed = vec![name.clone()];
            self.bind_parameter(f, &name, value_slot, parameters)?;
            if let Some(supplied_p) = &optional.supplied_p {
                let supplied_name = param_name(supplied_p)?;
                shadowed.push(supplied_name.clone());
                self.bind_parameter(f, &supplied_name, flag_slot, parameters)?;
            }
            self.push_declarations_shadowing(&[], &shadowed);
        }
        Ok(())
    }

    fn bind_rest_and_keys(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        let rest = if list.rest.is_some() || !list.keys.is_empty() {
            Some(Self::make_rest_list(f, list)?)
        } else {
            None
        };
        if let Some(rest_name) = &list.rest {
            let rest_name = param_name(rest_name)?;
            let value = rest.ok_or_else(|| LowerError::Ir {
                detail: "rest parameter has no argument list".to_owned(),
            })?;
            self.bind_parameter(f, &rest_name, value, parameters)?;
            self.push_declarations_shadowing(&[], std::slice::from_ref(&rest_name));
        }
        if !list.keys.is_empty() {
            let rest = rest.ok_or_else(|| LowerError::Ir {
                detail: "keyword parameters have no argument list".to_owned(),
            })?;
            let allow_other_keys = if list.allow_other_keys {
                f.word_constant(Constant::T)?
            } else {
                f.nil()?
            };
            let mut allowed = f.nil()?;
            for key in list.keys.iter().rev() {
                let keyword = f.symbol(&key.keyword)?;
                f.safepoint()?;
                allowed = f.one(
                    OpKind::Builtin {
                        name: "CONS".to_owned(),
                        args: vec![keyword, allowed],
                        specialization: None,
                        specialization_disabled: self.specialization_disabled(),
                    },
                    Ty::Word,
                )?;
            }
            {
                let check_arguments = vec![rest, allow_other_keys, allowed];
                f.safepoint()?;
                f.one(
                    OpKind::Builtin {
                        name: "check-keywords".to_owned(),
                        args: check_arguments,
                        specialization: None,
                        specialization_disabled: self.specialization_disabled(),
                    },
                    Ty::Word,
                )?;
            }
            for key in &list.keys {
                let name = param_name(&key.name)?;
                let keyword = f.symbol(&key.keyword)?;
                f.safepoint()?;
                let value = f.one(
                    OpKind::Builtin {
                        name: "keyword-value".to_owned(),
                        args: vec![rest, keyword],
                        specialization: None,
                        specialization_disabled: self.specialization_disabled(),
                    },
                    Ty::Word,
                )?;
                f.safepoint()?;
                let supplied = f.one(
                    OpKind::Builtin {
                        name: "keyword-supplied-p".to_owned(),
                        args: vec![rest, keyword],
                        specialization: None,
                        specialization_disabled: self.specialization_disabled(),
                    },
                    Ty::Word,
                )?;
                let value = self.bind_keyword_default(f, key, value, supplied)?;
                let mut shadowed = vec![name.clone()];
                self.bind_parameter(f, &name, value, parameters)?;
                if let Some(supplied_p) = &key.supplied_p {
                    let supplied_name = param_name(supplied_p)?;
                    shadowed.push(supplied_name.clone());
                    self.bind_parameter(f, &supplied_name, supplied, parameters)?;
                }
                self.push_declarations_shadowing(&[], &shadowed);
            }
        }
        Ok(())
    }

    fn bind_aux(
        &mut self,
        f: &mut FunctionLowerer,
        list: &LambdaList,
        parameters: &mut Parameters,
    ) -> Result<(), LowerError> {
        for aux in &list.aux {
            let value = match aux.default.as_ref() {
                Some(form) => self.lower_expr(f, form)?,
                None => f.nil()?,
            };
            if f.is_terminated() {
                return Ok(());
            }
            let name = param_name(&aux.name)?;
            self.bind_parameter(f, &name, value, parameters)?;
            self.push_declarations_shadowing(&[], std::slice::from_ref(&name));
        }
        Ok(())
    }

    fn make_rest_list(f: &mut FunctionLowerer, list: &LambdaList) -> Result<ValueId, LowerError> {
        let start = list.required.len() + list.optional.len();
        let start = i64::try_from(start).map_err(|_| LowerError::Ir {
            detail: "rest parameter index does not fit i64".to_owned(),
        })?;
        let start = f.fixnum(start)?;
        let start = f.one(
            OpKind::Convert {
                op: Convert::I64ToWord,
                value: start,
            },
            Ty::Word,
        )?;
        let argc = f.one(OpKind::LoadArg { index: 0 }, Ty::Word)?;
        f.safepoint()?;
        f.one(
            OpKind::Builtin {
                name: "make-rest-list".to_owned(),
                args: vec![argc, start],
                specialization: None,
                specialization_disabled: false,
            },
            Ty::Word,
        )
    }

    fn bind_keyword_default(
        &mut self,
        f: &mut FunctionLowerer,
        key: &crate::lambda_list::KeyParam,
        value: ValueId,
        supplied: ValueId,
    ) -> Result<ValueId, LowerError> {
        let nil = f.nil()?;
        let condition = f.one(
            OpKind::Compare {
                op: Compare::Ne,
                left: supplied,
                right: nil,
            },
            Ty::Bool,
        )?;
        let start = f.current_block();
        let present = self.block(f, Vec::new());
        let default = self.block(f, Vec::new());
        let result = f.fresh_value();
        let merge = self.block(f, vec![(Ty::Word, result)]);
        f.position(start)?;
        f.terminate(Terminator::Branch {
            condition,
            then_target: present,
            then_args: Vec::new(),
            else_target: default,
            else_args: Vec::new(),
        })?;
        f.position(present)?;
        f.terminate(Terminator::Jump {
            target: merge,
            args: vec![value],
        })?;
        f.position(default)?;
        let default_value = match key.default.as_ref() {
            Some(form) => self.lower_expr(f, form)?,
            None => f.nil()?,
        };
        if !f.is_terminated() {
            f.terminate(Terminator::Jump {
                target: merge,
                args: vec![default_value],
            })?;
        }
        f.position(merge)?;
        Ok(result)
    }
}

/// Analyze every form of a lambda that can see its parameters.
fn analyze_lambda(lambda: &LambdaExpr) -> capture::Analysis {
    let list = &lambda.lambda_list;
    let forms = list
        .optional
        .iter()
        .filter_map(|optional| optional.default.as_ref())
        .chain(list.keys.iter().filter_map(|key| key.default.as_ref()))
        .chain(list.aux.iter().filter_map(|aux| aux.default.as_ref()))
        .chain(&lambda.body)
        .cloned()
        .collect::<Vec<_>>();
    capture::analyze(&forms)
}

fn param_name(name: &ParamName) -> Result<SymbolRef, LowerError> {
    match name {
        ParamName::Symbol(symbol) => Ok(symbol.clone()),
        ParamName::Pattern(_) => Err(LowerError::UnsupportedLambdaList {
            feature: "destructuring parameter",
        }),
    }
}

pub(super) fn lambda_params(list: &LambdaList) -> Result<Vec<Param>, LowerError> {
    let mut params = vec![Param {
        name: "argc".to_owned(),
        ty: Ty::Word,
    }];
    for name in &list.required {
        params.push(Param {
            name: param_name(name)?.name,
            ty: Ty::Word,
        });
    }
    for optional in &list.optional {
        params.push(Param {
            name: param_name(&optional.name)?.name,
            ty: Ty::Word,
        });
    }
    Ok(params)
}

pub(super) fn bind_captures(
    f: &mut FunctionLowerer,
    captures: &[super::super::lambda::Capture],
) -> Result<(), LowerError> {
    for (index, (name, slot)) in captures.iter().enumerate() {
        let capture = param_index(index)?;
        let loaded = f.one(OpKind::LoadCapture { index: capture }, Ty::Word)?;
        match slot {
            Slot::Value(_) => f.env().bind_variable(name.clone(), Slot::Value(loaded)),
            Slot::Cell(_) => f.env().bind_variable(name.clone(), Slot::Cell(loaded)),
        }
    }
    Ok(())
}

pub(super) fn bind_let(
    f: &mut FunctionLowerer,
    name: &SymbolRef,
    value: ValueId,
    analysis: &capture::Analysis,
) -> Result<(), LowerError> {
    if analysis.needs_cell(name) {
        let cell = f.one(OpKind::MakeValueCell { value }, Ty::Word)?;
        f.env().bind_variable(name.clone(), Slot::Cell(cell));
    } else {
        f.env().bind_variable(name.clone(), Slot::Value(value));
    }
    Ok(())
}

fn param_index(index: usize) -> Result<u8, LowerError> {
    u8::try_from(index).map_err(|_| LowerError::Ir {
        detail: "parameter index exceeds 255".to_owned(),
    })
}
