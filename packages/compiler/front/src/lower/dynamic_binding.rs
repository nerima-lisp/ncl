//! Dynamic (special-variable) binding for `let`/`let*`.

use ncl_ir::{
    BlockId, HandlerKind, HandlerRegion, HandlerRegionId, OpKind, Terminator, Ty, ValueId,
};

use crate::ast::Expr;
use crate::declaration::Declaration;
use crate::symbols::SymbolRef;

use super::super::capture;
use super::super::error::LowerError;
use super::super::function::FunctionLowerer;
use super::Context;
use super::params::bind_let;

/// An open dynamic binding, waiting for [`Context::close_dynamic_binding`].
pub(super) struct DynamicBinding {
    symbols: ValueId,
    values: ValueId,
    region_id: HandlerRegionId,
    first_new_region: usize,
    start: BlockId,
    first_new_block: usize,
}

struct LetScope<'a> {
    specials: &'a [SymbolRef],
    analysis: &'a capture::Analysis,
    declarations: &'a [Declaration],
    shadowed: &'a [SymbolRef],
}

/// The names a `let`/`let*`'s declarations mark special: those declared
/// `(special name*)` locally in the body, and those the front end folded in
/// from a prior global proclamation (`defvar`, `defparameter`, `declaim`, or
/// `proclaim`).
pub(super) fn special_names(declarations: &[Declaration]) -> Vec<SymbolRef> {
    declarations
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::Special(names) => Some(names.iter().cloned()),
            _ => None, // check-added-lines: allow(wildcard) only special declarations mark a binding
        })
        .flatten()
        .collect()
}

impl Context<'_> {
    pub(super) fn lower_let(
        &mut self,
        f: &mut FunctionLowerer,
        sequential: bool,
        bindings: &[crate::ast::LetBinding],
        declarations: &[Declaration],
        body: &[Expr],
    ) -> Result<ValueId, LowerError> {
        if f.is_terminated() {
            // No value exists on this path; the caller must keep the terminated state.
            return Ok(f.fresh_value());
        }
        let specials = special_names(declarations);
        let shadowed = bindings
            .iter()
            .map(|binding| binding.name.clone())
            .collect::<Vec<_>>();
        // An init form can assign an earlier binding of the same `let*`.
        let scoped = bindings
            .iter()
            .filter_map(|binding| binding.value.clone())
            .chain(body.iter().cloned())
            .collect::<Vec<_>>();
        let analysis = capture::analyze(&scoped);
        let scope = LetScope {
            specials: &specials,
            analysis: &analysis,
            declarations,
            shadowed: &shadowed,
        };
        f.env().push();
        let value = if sequential {
            self.lower_let_sequential(f, bindings, &scope, body)?
        } else {
            let mut evaluated = Vec::with_capacity(bindings.len());
            let mut terminated_value = None;
            for binding in bindings {
                if f.is_terminated() {
                    break;
                }
                let value = match binding.value.as_ref() {
                    Some(form) => self.lower_expr(f, form)?,
                    None => f.nil()?,
                };
                evaluated.push(value);
                if f.is_terminated() {
                    terminated_value = Some(value);
                    break;
                }
            }
            if let Some(value) = terminated_value {
                value
            } else if f.is_terminated() {
                f.fresh_value()
            } else {
                self.lower_let_parallel(f, bindings, &evaluated, &scope, body)?
            }
        };
        f.env().pop();
        Ok(value)
    }

    /// Lower a `let*`'s remaining bindings and body, evaluating each init
    /// form immediately before installing its binding (so a later binding's
    /// init form observes an earlier special's new dynamic value, matching
    /// sequential `let*` semantics) and dynamically rebinding every name
    /// `declarations` marks special rather than giving it a lexical slot.
    fn lower_let_sequential(
        &mut self,
        f: &mut FunctionLowerer,
        bindings: &[crate::ast::LetBinding],
        scope: &LetScope<'_>,
        body: &[Expr],
    ) -> Result<ValueId, LowerError> {
        let Some((binding, rest)) = bindings.split_first() else {
            self.push_declarations_shadowing(scope.declarations, scope.shadowed);
            let result = self.lower_body_declaring(f, scope.specials, body);
            self.pop_declarations();
            return result;
        };
        let value = match binding.value.as_ref() {
            Some(form) => self.lower_expr(f, form)?,
            None => f.nil()?,
        };
        if f.is_terminated() {
            return Ok(value);
        }
        self.push_declarations_shadowing(&[], std::slice::from_ref(&binding.name));
        let result = if scope.specials.contains(&binding.name) {
            self.lower_dynamic_binding(f, &binding.name, value, move |ctx, f| {
                ctx.lower_let_sequential(f, rest, scope, body)
            })
        } else {
            bind_let(f, &binding.name, value, scope.analysis)
                .and_then(|()| self.lower_let_sequential(f, rest, scope, body))
        };
        self.pop_declarations();
        result
    }

    /// Lower a `let`'s remaining bindings and body from already-evaluated
    /// init values (`let` evaluates every init form before any binding takes
    /// effect), dynamically rebinding every name `declarations` marks special
    /// rather than giving it a lexical slot.
    fn lower_let_parallel(
        &mut self,
        f: &mut FunctionLowerer,
        bindings: &[crate::ast::LetBinding],
        values: &[ValueId],
        scope: &LetScope<'_>,
        body: &[Expr],
    ) -> Result<ValueId, LowerError> {
        let (Some((binding, rest_bindings)), Some((&value, rest_values))) =
            (bindings.split_first(), values.split_first())
        else {
            self.push_declarations_shadowing(scope.declarations, scope.shadowed);
            let result = self.lower_body_declaring(f, scope.specials, body);
            self.pop_declarations();
            return result;
        };
        if scope.specials.contains(&binding.name) {
            self.lower_dynamic_binding(f, &binding.name, value, move |ctx, f| {
                ctx.lower_let_parallel(f, rest_bindings, rest_values, scope, body)
            })
        } else {
            bind_let(f, &binding.name, value, scope.analysis)?;
            self.lower_let_parallel(f, rest_bindings, rest_values, scope, body)
        }
    }

    /// Lower `body` with every name in `specials` referring to its dynamic
    /// binding, including a name the body's declarations mention without
    /// binding it.
    pub(super) fn lower_body_declaring(
        &mut self,
        f: &mut FunctionLowerer,
        specials: &[SymbolRef],
        body: &[Expr],
    ) -> Result<ValueId, LowerError> {
        f.env().push();
        for name in specials {
            f.env().bind_special(name.clone());
        }
        let result = self.lower_body(f, body);
        f.env().pop();
        result
    }

    /// Dynamically rebind one special variable around `continuation`.
    fn lower_dynamic_binding(
        &mut self,
        f: &mut FunctionLowerer,
        name: &SymbolRef,
        value: ValueId,
        continuation: impl FnOnce(&mut Self, &mut FunctionLowerer) -> Result<ValueId, LowerError>,
    ) -> Result<ValueId, LowerError> {
        self.open_dynamic_binding(f, name, value)
            .and_then(|binding| {
                continuation(self, f)
                    .and_then(|inner| self.close_dynamic_binding(f, &binding, inner))
            })
    }

    /// Rebind one special variable's global value cell until the matching
    /// [`Self::close_dynamic_binding`], restoring the previous value (bound or
    /// unbound) when leaving normally and when a non-local exit unwinds past
    /// this point. Bindings close in the reverse order of opening.
    ///
    /// This reuses exactly the `progv` handler-region machinery (the same
    /// GC-safe binding stack, established via [`HandlerKind::Progv`] and the
    /// `EnterProgv`/`LeaveProgv` runtime functions): a binding that names a
    /// special variable behaves precisely like a one-variable `progv` wrapped
    /// around the rest of the form.
    pub(super) fn open_dynamic_binding(
        &mut self,
        f: &mut FunctionLowerer,
        name: &SymbolRef,
        value: ValueId,
    ) -> Result<DynamicBinding, LowerError> {
        let symbol = f.symbol(name)?;
        let nil = f.nil()?;
        f.safepoint()?;
        let symbols = f.one(
            OpKind::Builtin {
                name: "CONS".to_owned(),
                args: vec![symbol, nil],
                specialization: None,
                specialization_disabled: self.specialization_disabled(),
            },
            Ty::Word,
        )?;
        f.safepoint()?;
        let values = f.one(
            OpKind::Builtin {
                name: "CONS".to_owned(),
                args: vec![value, nil],
                specialization: None,
                specialization_disabled: self.specialization_disabled(),
            },
            Ty::Word,
        )?;
        let region_id = HandlerRegionId(self.next_region);
        self.next_region += 1;
        let first_new_region = self.regions.len();
        let start = self.enter(f, region_id)?;
        f.env().bind_special(name.clone());
        Ok(DynamicBinding {
            symbols,
            values,
            region_id,
            first_new_region,
            start,
            first_new_block: self.blocks.len(),
        })
    }

    /// End `binding`, yielding `inner` on the path that leaves it normally.
    pub(super) fn close_dynamic_binding(
        &mut self,
        f: &mut FunctionLowerer,
        binding: &DynamicBinding,
        inner: ValueId,
    ) -> Result<ValueId, LowerError> {
        let protected = self.protected_blocks(
            f,
            binding.start,
            binding.first_new_block,
            binding.first_new_region,
        );
        let body_end = f.current_block();
        let normal_path = !f.is_terminated();
        let merge = if normal_path {
            let result = f.fresh_value();
            Some((self.block(f, vec![(Ty::Word, result)]), result))
        } else {
            None
        };
        if let Some((merge, _)) = merge {
            f.position(body_end)?;
            self.leave(f, binding.region_id)?;
            f.terminate(Terminator::Jump {
                target: merge,
                args: vec![inner],
            })?;
        }
        let handler = self.block(f, Vec::new());
        self.leave(f, binding.region_id)?;
        let restored_value = f.nil()?;
        f.terminate(Terminator::Return {
            values: vec![restored_value],
        })?;
        self.regions.push(HandlerRegion {
            id: binding.region_id,
            kind: HandlerKind::Progv,
            protected,
            handler,
            cleanup: None,
            catch_tag: None,
            binding_targets: vec![binding.symbols, binding.values],
            depth: 0,
            parent: None,
        });
        if let Some((merge, result)) = merge {
            f.position(merge)?;
            Ok(result)
        } else {
            Ok(inner)
        }
    }
}
