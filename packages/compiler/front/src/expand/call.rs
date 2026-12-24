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
                let datum = self.datum(form)?;
                Ok(Step::Done(Expr::Constant(datum)))
            }
        }
    }

    fn expand_function_literal(&mut self, form: Word) -> Result<Step, FrontError> {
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
        if let Some(expansion) = self.symbol_macro_expansion(&name) {
            return Ok(Step::Done(expansion));
        }
        if name.is_named("COMMON-LISP", "NIL") {
            return Ok(Step::Done(Expr::Constant(Literal::Nil)));
        }
        if name.is_named("COMMON-LISP", "T") {
            return Ok(Step::Done(Expr::Constant(Literal::T)));
        }
        if name.is_keyword() {
            return Ok(Step::Done(Expr::Constant(Literal::Symbol(name))));
        }
        Ok(Step::Done(Expr::Variable(name)))
    }

    /// Resolve a symbol macro, following a chain of symbol macros.
    ///
    /// A symbol macro expands to the form recorded by `symbol-macrolet`; when
    /// that form is itself a bare reference to another symbol macro, the chain
    /// is followed so `(symbol-macrolet ((x y) (y 1)) x)` resolves to `1`.
    fn symbol_macro_expansion(&self, name: &SymbolRef) -> Option<Expr> {
        let mut expansion = self.env.lookup_symbol_macro(name)?.expansion.clone();
        let mut remaining = SYMBOL_MACRO_LIMIT;
        while remaining > 0 {
            let Expr::Variable(inner) = &expansion else {
                break;
            };
            let Some(next) = self.env.lookup_symbol_macro(inner) else {
                break;
            };
            expansion = next.expansion.clone();
            remaining -= 1;
        }
        Some(expansion)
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
        if let Some(binding) = self.env.lookup_macro(&name) {
            let binding = binding.clone();
            let environment = self.environment_object()?;
            let replacement = Self::call_local_macro(
                &mut self.caller,
                self.ctx,
                self.runtime,
                &binding,
                form.get(),
                environment,
            )?;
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
        if let Some(name) = self.global_macro_name(&name, head.get())? {
            let replacement =
                self.global_macro_replacement(&name, form.get(), elements.as_slice())?;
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

    /// Expand `form` while its operator is a global macro, leaving the subforms
    /// alone. `load` uses this to find the top level forms that a macro call
    /// stands for (CLHS 3.2.3.1).
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a macro cannot be called, or when expansion
    /// exceeds the limit that [`Self::expand`] has.
    pub fn expand_global_macros(&mut self, form: Word) -> Result<Word, FrontError> {
        let current = HeapRootedWord::new(self.ctx, form)?;
        let mut remaining = MACROEXPANSION_LIMIT;
        let result = loop {
            match self.global_macro_step(current.get()) {
                Ok(None) => break Ok(current.get()),
                Ok(Some((name, _))) if remaining == 0 => {
                    break Err(FrontError::MacroExpansion {
                        name,
                        detail: "expansion limit exceeded".to_owned(),
                    });
                }
                Ok(Some((_, replacement))) => {
                    remaining -= 1;
                    current.set(replacement);
                }
                Err(error) => break Err(error),
            }
        };
        current.release()?;
        result
    }

    /// The macro and replacement of `form`, when it is a global macro call.
    fn global_macro_step(&mut self, form: Word) -> Result<Option<(SymbolRef, Word)>, FrontError> {
        if !form.is_cons() {
            return Ok(None);
        }
        let form = HeapRootedWord::new(self.ctx, form)?;
        let elements = self.elements(form.get())?;
        let Some(head) = elements.first() else {
            return Ok(None);
        };
        if !matches!(classify_form(self.ctx, head.get()), ObjectRef::Symbol(_)) {
            return Ok(None);
        }
        let name = self.symbol(head.get())?;
        if self.is_named(head.get(), "LAMBDA")?
            || SpecialForm::from_symbol(&name).is_some()
            || self.env.lookup_macro(&name).is_some()
            || self.env.lookup_function(&name)
        {
            return Ok(None);
        }
        let Some(name) = self.global_macro_name(&name, head.get())? else {
            return Ok(None);
        };
        let replacement = self.global_macro_replacement(&name, form.get(), elements.as_slice())?;
        Ok(Some((name, replacement)))
    }

    /// The global macro that a call whose operator is `head` expands with.
    fn global_macro_name(
        &mut self,
        name: &SymbolRef,
        head: Word,
    ) -> Result<Option<SymbolRef>, FrontError> {
        let head = HeapRootedWord::new(self.ctx, head)?;
        if name.package_name() == Some("COMMON-LISP-USER") {
            let package = self
                .runtime
                .find_package(self.ctx, "COMMON-LISP")
                .ok_or_else(|| FrontError::MacroExpansion {
                    name: name.clone(),
                    detail: "COMMON-LISP package is not present".to_owned(),
                })?;
            let (symbol, _) = Package::from_word(package)
                .intern(self.ctx, self.runtime, &name.name)
                .map_err(|error| FrontError::MacroExpansion {
                    name: name.clone(),
                    detail: error.to_string(),
                })?;
            if symbol_is_macro(self.ctx, symbol)? {
                return Ok(Some(SymbolRef::interned("COMMON-LISP", &name.name)));
            }
        }
        Ok(symbol_is_macro(self.ctx, head.get())?.then(|| name.clone()))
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
        let environment = self.environment_object()?;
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
