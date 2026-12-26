//! Macroexpansion steps of the form expander.
//!
//! These methods resolve one form to an [`Expr`] or to a replacement that must
//! be expanded again. They live apart from `expand` to keep both files small.

use ncl_object::{
    HeapRootedWord, ObjectRef, Package, Runtime, ThreadContext, Word, car, symbol_is_macro,
};

use crate::ast::{Expr, FunctionDesignator, Operator};
use crate::env::MacroBinding;
use crate::error::FrontError;
use crate::expand::{FormExpander, MACROEXPANSION_LIMIT, SYMBOL_MACRO_LIMIT};
use crate::form::classify_form;
use crate::literal::Literal;
use crate::macro_caller::MacroCaller;
use crate::special::{self, SpecialForm};
use crate::symbols::SymbolRef;

/// The result of one expansion step.
pub(super) enum Step {
    /// The form is fully expanded.
    Done(Expr),
    /// The form was macroexpanded and must be expanded again.
    Retry {
        /// The macro that produced the replacement.
        name: SymbolRef,
        /// The replacement form.
        form: Word,
    },
}

impl<'a> FormExpander<'a> {
    /// Expand one step of a form.
    pub(super) fn expand_step(&mut self, form: Word) -> Result<Step, FrontError> {
        match classify_form(self.ctx, form) {
            ObjectRef::Symbol(_) => self.expand_symbol(form),
            ObjectRef::Cons(_) => self.expand_cons(form),
            ObjectRef::Function(_) | ObjectRef::Closure(_) => self.expand_function_literal(form),
            _ => {
                let datum = self.constant(form)?;
                Ok(Step::Done(Expr::Constant(datum)))
            }
        }
    }

    fn expand_function_literal(&mut self, form: Word) -> Result<Step, FrontError> {
        if self.uninterned.holds_constants {
            return Ok(Step::Done(Expr::Constant(self.constant(form)?)));
        }
        let name = crate::form::global_function_name(self.ctx, &mut self.uninterned, form)?;
        if self.env.lookup_function(&name) {
            return Err(FrontError::UnsupportedLiteral);
        }
        Ok(Step::Done(Expr::Function(FunctionDesignator::Name(name))))
    }

    /// Expand a symbol in value position.
    fn expand_symbol(&mut self, word: Word) -> Result<Step, FrontError> {
        if word == Word::NIL {
            return Ok(Step::Done(Expr::Constant(Literal::Nil)));
        }
        let name = self.symbol(word)?;
        if let Some(form) = self.symbol_macro_form(&name, word)? {
            return self.expand_symbol_macro(name, form);
        }
        if name.is_named("COMMON-LISP", "T") {
            return Ok(Step::Done(Expr::Constant(Literal::T)));
        }
        if name.is_keyword() {
            return Ok(Step::Done(Expr::Constant(Literal::Symbol(name))));
        }
        Ok(Step::Done(Expr::Variable(name)))
    }

    /// Expand `form`, which the symbol macro `name` stands for, in the lexical
    /// environment of the reference.
    fn expand_symbol_macro(&mut self, name: SymbolRef, form: Word) -> Result<Step, FrontError> {
        if self.symbol_macro_depth == SYMBOL_MACRO_LIMIT {
            return Err(FrontError::MacroExpansion {
                name,
                detail: "expansion limit exceeded".to_owned(),
            });
        }
        self.symbol_macro_depth += 1;
        let expanded = self.expand(form);
        self.symbol_macro_depth -= 1;
        expanded.map(Step::Done)
    }

    /// Expand a cons form.
    fn expand_cons(&mut self, form: Word) -> Result<Step, FrontError> {
        let form = HeapRootedWord::new(self.ctx, form)?;
        let elements = self.elements(form.get())?;
        let Some((head, arguments)) = elements.split_first() else {
            return Ok(Step::Done(Expr::Constant(Literal::Nil)));
        };
        if head.get().is_cons() {
            return self.expand_lambda_call(elements.as_slice());
        }
        if !matches!(classify_form(self.ctx, head.get()), ObjectRef::Symbol(_)) {
            return Err(FrontError::InvalidOperator {
                detail: "operator is not a symbol".to_owned(),
            });
        }
        let name = self.symbol(head.get())?;
        if self.is_named(head.get(), "LAMBDA")? {
            return Ok(Step::Done(Expr::Lambda(Box::new(
                self.expand_lambda(form.get())?,
            ))));
        }
        if let Some(kind) = SpecialForm::from_symbol(&name) {
            return Ok(Step::Done(special::parse(self, kind, form.get())?));
        }
        let depth = self.ctx.dynamic_frame_depth();
        let local = self.local_macro_replacement(&name, &form);
        let local = match local {
            Ok(local) => local,
            Err(error) => return self.defer_macro_error(error, depth),
        };
        if let Some(replacement) = local {
            return Ok(Step::Retry {
                name,
                form: replacement,
            });
        }
        // A local function hides the global macro and compiler macro of its name.
        if self.env.lookup_function(&name) {
            let arguments = self.expand_rooted_all(arguments)?;
            return Ok(Step::Done(Expr::Call {
                operator: Operator::Name(name),
                arguments,
            }));
        }
        let global = self.global_macro_call(&name, head, &form, elements.as_slice());
        let global = match global {
            Ok(global) => global,
            Err(error) => return self.defer_macro_error(error, depth),
        };
        if let Some((name, replacement)) = global {
            return Ok(Step::Retry {
                name,
                form: replacement,
            });
        }
        let registry = self.registry;
        if let Some(entry) = registry.lookup(&name)
            && entry.arity.accepts(arguments.len())
            && let Some(replacement) = (entry.expander)(self.ctx, self.runtime, form.get())?
        {
            return Ok(Step::Retry {
                name,
                form: replacement,
            });
        }
        let arguments = self.expand_rooted_all(arguments)?;
        Ok(Step::Done(Expr::Call {
            operator: Operator::Name(name),
            arguments,
        }))
    }

    fn defer_macro_error(&mut self, error: FrontError, depth: usize) -> Result<Step, FrontError> {
        if !matches!(error, FrontError::MacroExpansion { .. })
            || !self.defer_macro_errors
            || !self.uninterned.holds_constants
        {
            return Err(error);
        }
        let Some(condition) = self.ctx.take_pending_condition() else {
            return Err(error);
        };
        self.ctx.finish_non_local_exit(depth);
        let condition = HeapRootedWord::new(self.ctx, condition)?;
        let condition = self.constant(condition.get())?;
        self.deferred_macro_errors.push(error.to_string());
        Ok(Step::Done(Expr::Call {
            operator: Operator::Name(SymbolRef::interned("COMMON-LISP", "ERROR")),
            arguments: vec![Expr::Constant(condition)],
        }))
    }

    /// Replace the top-level form in `form` while it is a symbol macro, or a call
    /// of a macro that `keep` does not hold back, leaving the subforms alone.
    /// File processing uses this to find the top-level forms that a macro form
    /// stands for (CLHS 3.2.3.1). The local macros in scope are those that
    /// [`Self::enter_top_level_macros`] added.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a macro cannot be called, or when expansion
    /// exceeds the limit that [`Self::expand`] has.
    pub fn expand_top_level_macros(
        &mut self,
        form: &HeapRootedWord,
        keep: impl Fn(&SymbolRef) -> bool,
    ) -> Result<(), FrontError> {
        let mut remaining = MACROEXPANSION_LIMIT;
        while let Some((name, replacement)) = self.top_level_macro_step(form, &keep)? {
            if remaining == 0 {
                return Err(FrontError::MacroExpansion {
                    name,
                    detail: "expansion limit exceeded".to_owned(),
                });
            }
            remaining -= 1;
            form.set(replacement);
        }
        Ok(())
    }

    /// The macro and replacement of `form`, when it is a symbol macro or a call
    /// of a macro that `keep` does not hold back.
    fn top_level_macro_step(
        &mut self,
        form: &HeapRootedWord,
        keep: impl Fn(&SymbolRef) -> bool,
    ) -> Result<Option<(SymbolRef, Word)>, FrontError> {
        if !form.get().is_cons() {
            let expansion = self.symbol_macro_source(form.get())?;
            return Ok(expansion.map(|(name, source)| (name, source.get())));
        }
        let elements = self.elements(form.get())?;
        let Some(head) = elements.first() else {
            return Ok(None);
        };
        let Ok(name) = self.symbol(head.get()) else {
            return Ok(None);
        };
        if name.name == "LAMBDA" || SpecialForm::from_symbol(&name).is_some() || keep(&name) {
            return Ok(None);
        }
        if let Some(replacement) = self.local_macro_replacement(&name, form)? {
            return Ok(Some((name, replacement)));
        }
        self.global_macro_call(&name, head, form, elements.as_slice())
    }

    /// The form that replaces `form`, a call of `name`, when a local macro has
    /// that name.
    fn local_macro_replacement(
        &mut self,
        name: &SymbolRef,
        form: &HeapRootedWord,
    ) -> Result<Option<Word>, FrontError> {
        let Some(binding) = self.env.lookup_macro(name).cloned() else {
            return Ok(None);
        };
        let environment = self.environment_object();
        Self::call_local_macro(
            &mut self.caller,
            self.ctx,
            self.runtime,
            &binding,
            form.get(),
            environment,
        )
        .map(Some)
    }

    /// The global macro that `form`, a call of `name`, expands with, and the
    /// form that replaces it.
    fn global_macro_call(
        &mut self,
        name: &SymbolRef,
        head: &HeapRootedWord,
        form: &HeapRootedWord,
        elements: &[HeapRootedWord],
    ) -> Result<Option<(SymbolRef, Word)>, FrontError> {
        let inherited_macro = if name.package_name() == Some("COMMON-LISP-USER") {
            let package = self
                .runtime
                .find_package(self.ctx, "COMMON-LISP")
                .ok_or_else(|| FrontError::MacroExpansion {
                    name: name.clone(),
                    detail: "COMMON-LISP package is not present".to_owned(),
                })?;
            let standard = Package::from_word(package)
                .find_symbol_by_name(self.ctx, &name.name)
                .map_err(|error| FrontError::MacroExpansion {
                    name: name.clone(),
                    detail: error.to_string(),
                })?;
            let is_macro = match standard {
                Some((symbol, _)) => symbol_is_macro(self.ctx, symbol)?,
                None => false,
            };
            is_macro.then(|| SymbolRef::interned("COMMON-LISP", &name.name))
        } else {
            None
        };
        let macro_name = if let Some(inherited) = inherited_macro {
            inherited
        } else if symbol_is_macro(self.ctx, head.get())? {
            name.clone()
        } else {
            return Ok(None);
        };
        let replacement = self.global_macro_replacement(&macro_name, form.get(), elements)?;
        Ok(Some((macro_name, replacement)))
    }

    /// The form a global macro call is replaced with.
    fn global_macro_replacement(
        &mut self,
        macro_name: &SymbolRef,
        form: Word,
        elements: &[HeapRootedWord],
    ) -> Result<Word, FrontError> {
        if let Some(replacement) = self.substitute_places(macro_name, elements)? {
            return Ok(replacement);
        }
        let environment = self.environment_object();
        Self::call_global_macro(
            &mut self.caller,
            self.ctx,
            self.runtime,
            macro_name,
            form,
            environment,
        )
    }

    /// Expand a call whose operator is a lambda expression.
    fn expand_lambda_call(&mut self, elements: &[HeapRootedWord]) -> Result<Step, FrontError> {
        let Some((head, arguments)) = elements.split_first() else {
            return Ok(Step::Done(Expr::Constant(Literal::Nil)));
        };
        let head_symbol = car(self.ctx, head.get())?;
        let head_symbol = HeapRootedWord::new(self.ctx, head_symbol)?;
        if !self.is_named(head_symbol.get(), "LAMBDA")? {
            let operator = self
                .elements(head.get())
                .unwrap_or_default()
                .iter()
                .map(|item| {
                    let symbol = self.symbol(item.get()).ok();
                    symbol.map_or_else(|| "_".to_owned(), |symbol| symbol.name)
                })
                .collect::<Vec<_>>()
                .join(" ");
            return Err(FrontError::InvalidOperator {
                detail: format!(
                    "operator is neither a symbol nor a lambda expression: ({operator})"
                ),
            });
        }
        let lambda = self.expand_lambda(head.get())?;
        let arguments = self.expand_rooted_all(arguments)?;
        Ok(Step::Done(Expr::Call {
            operator: Operator::Lambda(Box::new(lambda)),
            arguments,
        }))
    }

    /// Call a global macro through the installed caller.
    fn call_global_macro(
        caller: &mut Option<&'a mut dyn MacroCaller>,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        form: Word,
        environment: Word,
    ) -> Result<Word, FrontError> {
        caller.as_mut().map_or_else(
            || {
                Err(FrontError::MacroExpansion {
                    name: name.clone(),
                    detail: "no macro caller is installed".to_owned(),
                })
            },
            |caller| caller.call_macro(ctx, runtime, name, form, environment),
        )
    }

    /// Call a local macro through the installed caller.
    fn call_local_macro(
        caller: &mut Option<&'a mut dyn MacroCaller>,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        binding: &MacroBinding,
        form: Word,
        environment: Word,
    ) -> Result<Word, FrontError> {
        let (Some(caller), Some(function)) = (caller.as_mut(), binding.function.as_ref()) else {
            return Err(FrontError::MacroExpansion {
                name: binding.name.clone(),
                detail: "no macro caller is installed".to_owned(),
            });
        };
        caller.call_local_macro(
            ctx,
            runtime,
            &binding.name,
            function.get(),
            form,
            environment,
        )
    }
}
