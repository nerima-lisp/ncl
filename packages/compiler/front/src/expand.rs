//! Turning reader forms into the internal AST.
//!
//! The expander walks a `Word` form, resolves macros, and produces the frozen
//! AST. Macroexpansion goes through [`MacroCaller`]; the expander never
//! reverse-depends on the runtime.

use ncl_object::{
    HeapRootedWord, HeapRootedWords, ObjectError, ObjectRef, Runtime, ThreadContext, Word, car,
};
use ncl_types::lambda_body::{LambdaBodyElement, split_lambda_body_prefix};

use crate::ast::{Expr, LambdaExpr};
use crate::compiler_macro::MacroRegistry;
use crate::declaration::Declaration;
use crate::env::LexicalEnv;
use crate::error::FrontError;
use crate::form::{self, UninternedTable, classify_form};
use crate::literal::Literal;
use crate::macro_caller::MacroCaller;
use crate::symbols::SymbolRef;

mod call;
mod declared_types;
mod local_environment;
mod parameters;
mod places;

use call::Step;
pub(crate) use local_environment::LocalKind;

/// How many times one form is re-expanded before the expander gives up.
const MACROEXPANSION_LIMIT: usize = 256;

/// How many symbol macros one reference follows before the expander stops.
pub(super) const SYMBOL_MACRO_LIMIT: usize = 64;

/// Which lambda list syntax to parse.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LambdaListKind {
    /// An ordinary lambda list, as used by `lambda`, `flet`, and `labels`.
    Ordinary,
    /// A macro lambda list, as used by nested destructuring patterns.
    Macro,
}

/// A body: declarations, an optional docstring, and forms.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// The declarations that opened the body.
    pub declarations: Vec<Declaration>,
    /// The documentation string, if the body opened with one.
    pub docstring: Option<String>,
    /// The body forms.
    pub forms: Vec<Expr>,
}

/// Expansion state for one compilation unit.
pub struct FormExpander<'a> {
    ctx: &'a mut ThreadContext,
    runtime: &'a Runtime,
    caller: Option<&'a mut dyn MacroCaller>,
    registry: &'a MacroRegistry,
    env: LexicalEnv,
    /// The source form of each compound symbol macro in scope, innermost last.
    pub(crate) symbol_macro_places: Vec<(SymbolRef, HeapRootedWord)>,
    /// How many assignments through symbol macros are being expanded.
    assignment_depth: usize,
    uninterned: UninternedTable,
    /// The environment list after each local definition in scope.
    local_definitions: Vec<HeapRootedWord>,
    /// The globally special parameters of the lambda lists being expanded,
    /// innermost last.
    parameter_specials: Vec<SymbolRef>,
}

impl std::fmt::Debug for FormExpander<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormExpander")
            .field("has_caller", &self.caller.is_some())
            .field("environment", &self.env)
            .finish_non_exhaustive()
    }
}

impl<'a> FormExpander<'a> {
    /// Create an expander over one compilation unit.
    #[must_use]
    pub fn new(
        ctx: &'a mut ThreadContext,
        runtime: &'a Runtime,
        registry: &'a MacroRegistry,
    ) -> Self {
        let uninterned = UninternedTable::new(ctx);
        Self {
            ctx,
            runtime,
            caller: None,
            registry,
            env: LexicalEnv::new(),
            symbol_macro_places: Vec::new(),
            assignment_depth: 0,
            uninterned,
            local_definitions: Vec::new(),
            parameter_specials: Vec::new(),
        }
    }

    /// Install the macro caller used for global and local macro calls.
    pub fn set_caller(&mut self, caller: &'a mut dyn MacroCaller) {
        self.caller = Some(caller);
    }

    /// The object-layer context.
    #[must_use]
    pub const fn ctx(&mut self) -> &mut ThreadContext {
        self.ctx
    }

    /// The shared runtime.
    #[must_use]
    pub const fn runtime(&self) -> &Runtime {
        self.runtime
    }

    /// The lexical environment.
    #[must_use]
    pub const fn env(&self) -> &LexicalEnv {
        &self.env
    }

    /// The lexical environment, mutably.
    pub const fn env_mut(&mut self) -> &mut LexicalEnv {
        &mut self.env
    }

    /// Expand one form, following macro expansions to a fixed point.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the form is malformed, when a macro cannot
    /// be called, or when expansion exceeds `MACROEXPANSION_LIMIT`.
    pub fn expand(&mut self, form: Word) -> Result<Expr, FrontError> {
        let current = HeapRootedWord::new(self.ctx, form)?;
        let mut remaining = MACROEXPANSION_LIMIT;
        let result = loop {
            let step = self.expand_step(current.get());
            match step {
                Ok(Step::Done(expr)) => break Ok(expr),
                Ok(Step::Retry { name, form }) => {
                    if remaining == 0 {
                        break Err(FrontError::MacroExpansion {
                            name,
                            detail: "expansion limit exceeded".to_owned(),
                        });
                    }
                    remaining -= 1;
                    current.set(form);
                }
                Err(error) => break Err(error),
            }
        };
        current.release()?;
        result
    }

    /// Expand every form of a sequence.
    ///
    /// # Errors
    ///
    /// Returns the first [`FrontError`] raised by any form.
    pub fn expand_all(&mut self, forms: &[Word]) -> Result<Vec<Expr>, FrontError> {
        let rooted = HeapRootedWords::new(self.ctx, forms)?;
        self.expand_rooted_all(rooted.as_slice())
    }

    pub(crate) fn expand_rooted_all(
        &mut self,
        forms: &[HeapRootedWord],
    ) -> Result<Vec<Expr>, FrontError> {
        forms.iter().map(|form| self.expand(form.get())).collect()
    }

    /// Split the leading `(declare ...)` forms from a body.
    ///
    /// Returns the declarations and the index of the first body form, so a
    /// caller can apply the declarations to the environment before expanding.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a declaration is malformed.
    pub fn split_declarations(
        &mut self,
        forms: &[Word],
    ) -> Result<(Vec<Declaration>, usize), FrontError> {
        let rooted = HeapRootedWords::new(self.ctx, forms)?;
        let (declarations, remaining) = self.split_rooted_declarations(rooted.as_slice())?;
        Ok((declarations, forms.len() - remaining.len()))
    }

    fn split_rooted_declarations<'forms>(
        &mut self,
        forms: &'forms [HeapRootedWord],
    ) -> Result<(Vec<Declaration>, &'forms [HeapRootedWord]), FrontError> {
        let mut remaining = forms;
        let mut declarations = Vec::new();
        while let Some((form, rest)) = remaining.split_first() {
            if !self.is_declare_form(form.get())? {
                break;
            }
            declarations.extend(self.declarations(form.get())?);
            remaining = rest;
        }
        Ok((declarations, remaining))
    }

    /// Expand a body with declarations and an optional docstring before its forms.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a declaration or a form is malformed.
    pub fn expand_body(&mut self, forms: &[Word]) -> Result<Body, FrontError> {
        let rooted = HeapRootedWords::new(self.ctx, forms)?;
        self.expand_rooted_body(rooted.as_slice())
    }

    pub(crate) fn expand_rooted_body(
        &mut self,
        forms: &[HeapRootedWord],
    ) -> Result<Body, FrontError> {
        let mut elements = Vec::with_capacity(forms.len());
        for form in forms {
            let word = form.get();
            let element = if self.is_declare_form(word)? {
                LambdaBodyElement::Declaration
            } else if self.docstring(word)?.is_some() {
                LambdaBodyElement::String
            } else {
                LambdaBodyElement::Form
            };
            elements.push(element);
        }
        let prefix = split_lambda_body_prefix(&elements);
        let mut declarations = Vec::new();
        for (form, element) in forms.iter().zip(&elements).take(prefix.len()) {
            if *element == LambdaBodyElement::Declaration {
                declarations.extend(self.declarations(form.get())?);
            }
        }
        let docstring = prefix
            .docstring_index()
            .and_then(|index| forms.get(index))
            .map(|form| self.docstring(form.get()))
            .transpose()?
            .flatten();
        let body_forms = forms
            .get(prefix.len()..)
            .ok_or(ncl_object::ObjectError::TypeError)?;
        let expanded = self.expand_rooted_all(body_forms)?;
        Ok(Body {
            declarations,
            docstring,
            forms: expanded,
        })
    }

    /// Expand a body that has no docstring position, such as a `let` body.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a declaration or a form is malformed.
    pub fn expand_declared_body(&mut self, forms: &[Word]) -> Result<Body, FrontError> {
        let rooted = HeapRootedWords::new(self.ctx, forms)?;
        self.expand_rooted_declared_body(rooted.as_slice())
    }

    pub(crate) fn expand_rooted_declared_body(
        &mut self,
        forms: &[HeapRootedWord],
    ) -> Result<Body, FrontError> {
        let (declarations, forms) = self.split_rooted_declarations(forms)?;
        let expanded = self.expand_rooted_all(forms)?;
        Ok(Body {
            declarations,
            docstring: None,
            forms: expanded,
        })
    }

    /// Record the declarations that affect the lexical environment.
    ///
    /// `special` declarations make later references dynamic; `type` declarations
    /// record the declared type. Other specifiers are recorded in the AST by the
    /// caller and do not change the environment.
    pub fn apply_declarations(&mut self, declarations: &[Declaration]) {
        for declaration in declarations {
            match declaration {
                Declaration::Special(names) => {
                    for name in names {
                        self.env.bind_special(name.clone());
                    }
                }
                Declaration::Type {
                    type_specifier,
                    names,
                } => {
                    for name in names {
                        self.env.declare_type(name.clone(), type_specifier.clone());
                    }
                }
                _ => {}
            }
        }
    }

    /// Expand a `(lambda lambda-list body)` form.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the form is not a lambda expression or its
    /// lambda list is malformed.
    pub fn expand_lambda(&mut self, form: Word) -> Result<LambdaExpr, FrontError> {
        let elements = self.elements(form)?;
        let Some((head, rest)) = elements.split_first() else {
            return Err(FrontError::InvalidOperator {
                detail: "empty lambda expression".to_owned(),
            });
        };
        if !self.is_named(head.get(), "LAMBDA")? {
            return Err(FrontError::InvalidOperator {
                detail: "lambda expression does not start with lambda".to_owned(),
            });
        }
        let Some((lambda_list_form, body_forms)) = rest.split_first() else {
            return Err(FrontError::WrongNumberOfForms {
                operator: self.symbol(head.get())?,
                expected: "a lambda list",
                found: 0,
            });
        };
        self.expand_rooted_lambda_body(lambda_list_form, body_forms, LambdaListKind::Ordinary)
    }

    /// Expand a lambda list and body into a lambda expression.
    ///
    /// This is the shared body of `lambda` and `flet`/`labels` definitions; the
    /// caller supplies the lambda-list kind.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the lambda list or a body form is
    /// malformed.
    pub fn expand_lambda_body(
        &mut self,
        lambda_list_form: Word,
        body_forms: &[Word],
        kind: LambdaListKind,
    ) -> Result<LambdaExpr, FrontError> {
        let lambda_list = HeapRootedWord::new(self.ctx, lambda_list_form)?;
        let body_forms = HeapRootedWords::new(self.ctx, body_forms)?;
        self.expand_rooted_lambda_body(&lambda_list, body_forms.as_slice(), kind)
    }

    pub(crate) fn expand_rooted_lambda_body(
        &mut self,
        lambda_list_form: &HeapRootedWord,
        body_forms: &[HeapRootedWord],
        kind: LambdaListKind,
    ) -> Result<LambdaExpr, FrontError> {
        let mark = self.parameter_specials.len();
        self.env.push_scope();
        let lambda_list = self.expand_lambda_list(lambda_list_form.get(), kind)?;
        let global_specials = self.parameter_specials.split_off(mark);
        let body = self.expand_rooted_body(body_forms)?;
        self.apply_declarations(&body.declarations);
        self.env.pop_scope();
        let mut declarations = body.declarations;
        if !global_specials.is_empty() {
            declarations.push(Declaration::Special(global_specials));
        }
        Ok(LambdaExpr {
            lambda_list,
            declarations,
            docstring: body.docstring,
            body: body.forms,
        })
    }

    /// Make `quote` and self-evaluating objects refer to the very object
    /// written, as `eval` and `compile` require. The caller must then take the
    /// objects with [`Self::take_objects`].
    pub const fn hold_constants(&mut self) {
        self.uninterned.holds_constants = true;
    }

    /// Convert the object of a constant form into a [`Literal`].
    pub(crate) fn constant(&mut self, word: Word) -> Result<Literal, FrontError> {
        if self.uninterned.holds_constants
            && matches!(
                form::classify_form(self.ctx, word),
                ObjectRef::Cons(_)
                    | ObjectRef::String(_)
                    | ObjectRef::SimpleVector(_)
                    | ObjectRef::SpecializedArray(_)
                    | ObjectRef::Instance(_)
                    | ObjectRef::Function(_)
                    | ObjectRef::Closure(_)
            )
        {
            return form::held_literal(self.ctx, &mut self.uninterned, word);
        }
        self.datum(word)
    }

    /// Hand over the uninterned symbols the expanded forms name, with their
    /// identities.
    pub fn take_uninterned_symbols(
        &mut self,
    ) -> impl Iterator<Item = (u32, HeapRootedWord)> + use<> {
        self.uninterned.take_symbols()
    }

    /// Convert a form into a [`Literal`] datum.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the object is not representable.
    pub fn datum(&mut self, word: Word) -> Result<Literal, FrontError> {
        form::literal(self.ctx, self.runtime, &mut self.uninterned, word)
    }

    /// Hand over the objects the expanded forms refer to by
    /// [`Literal::Object`], with their identities.
    pub fn take_objects(&mut self) -> impl Iterator<Item = (u32, HeapRootedWord)> + use<> {
        self.uninterned.take_objects()
    }

    /// Convert a symbol word into a [`SymbolRef`].
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the word is not a symbol.
    pub fn symbol(&mut self, word: Word) -> Result<SymbolRef, FrontError> {
        form::symbol_ref(self.ctx, &mut self.uninterned, word)
    }

    /// The symbol that stands for the local function `(setf base)`.
    pub(crate) fn setf_name(&mut self, base: &SymbolRef) -> SymbolRef {
        self.uninterned.setf_name(base)
    }

    /// Convert a word in a variable position into a [`SymbolRef`].
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the word is not a symbol or is the constant
    /// `T`.
    pub fn variable(&mut self, word: Word) -> Result<SymbolRef, FrontError> {
        if word == Word::TRUE {
            return Err(ObjectError::TypeError.into());
        }
        self.symbol(word)
    }

    /// Collect the elements of a proper list.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the list is improper.
    pub fn elements(&mut self, word: Word) -> Result<HeapRootedWords, FrontError> {
        let elements = form::list(self.ctx, word)?;
        Ok(HeapRootedWords::new(self.ctx, &elements)?)
    }

    /// Whether `word` is the symbol `name`.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the object layer rejects a symbol.
    pub fn is_named(&mut self, word: Word, name: &str) -> Result<bool, FrontError> {
        if !matches!(classify_form(self.ctx, word), ObjectRef::Symbol(_)) {
            return Ok(false);
        }
        Ok(self.symbol(word)?.name == name)
    }

    /// Whether a form is a `(declare ...)` form.
    fn is_declare_form(&mut self, form: Word) -> Result<bool, FrontError> {
        if !form.is_cons() {
            return Ok(false);
        }
        let head = car(self.ctx, form)?;
        self.is_named(head, "DECLARE")
    }

    /// Read a leading docstring, if the word is a string.
    fn docstring(&self, word: Word) -> Result<Option<String>, FrontError> {
        match classify_form(self.ctx, word) {
            ObjectRef::String(_) => Ok(Some(form::word_string(self.ctx, word)?)),
            _ => Ok(None),
        }
    }
}
