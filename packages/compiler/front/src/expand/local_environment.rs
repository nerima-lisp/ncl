//! The lexical environment object handed to macro functions.
//!
//! The environment is a list of `(kind name . definition)` entries, innermost
//! first, where `kind` is `:FUNCTION`, `:MACRO`, `:SYMBOL-MACRO`, or
//! `:VARIABLE`. A macro entry holds the compiled expander, which takes the macro
//! call and its environment object, and a symbol-macro entry holds `(expansion)`
//! as source. A variable has an entry only where it hides a symbol macro. The
//! list is `NIL` when there is no entry in scope.

use std::rc::Rc;

use ncl_object::{HeapRootedWord, ObjectError, Package, Word, car, cdr, make_cons};

use super::FormExpander;
use crate::env::MacroBinding;
use crate::error::FrontError;
use crate::symbols::SymbolRef;

/// What a local definition makes of its name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalKind {
    /// An `flet` or `labels` function.
    Function,
    /// A `macrolet` macro.
    Macro,
    /// A `symbol-macrolet` symbol macro.
    SymbolMacro,
    /// A variable that hides a symbol macro.
    Variable,
}

impl LocalKind {
    const fn keyword(self) -> &'static str {
        match self {
            Self::Function => "FUNCTION",
            Self::Macro => "MACRO",
            Self::SymbolMacro => "SYMBOL-MACRO",
            Self::Variable => "VARIABLE",
        }
    }
}

impl FormExpander<'_> {
    /// A position to return to with [`Self::leave_local_definitions`].
    pub(crate) const fn local_definition_mark(&self) -> usize {
        self.local_definitions.len()
    }

    /// Drop the definitions recorded since `mark`.
    pub(crate) fn leave_local_definitions(&mut self, mark: usize) {
        self.local_definitions.truncate(mark);
    }

    /// Record the definition form `(name . definition)` as a `kind` entry.
    pub(crate) fn define_local(&mut self, kind: LocalKind, form: Word) -> Result<(), FrontError> {
        let form = HeapRootedWord::new(self.ctx, form)?;
        let package = self
            .runtime
            .find_package(self.ctx, "KEYWORD")
            .ok_or(ObjectError::Layout)?;
        let (keyword, _) =
            Package::from_word(package).intern(self.ctx, self.runtime, kind.keyword())?;
        let keyword = HeapRootedWord::new(self.ctx, keyword)?;
        let name = car(self.ctx, form.get())?;
        let name = HeapRootedWord::new(self.ctx, name)?;
        // A function entry is only ever looked up by name.
        let definition = if kind == LocalKind::Function {
            Word::NIL
        } else {
            cdr(self.ctx, form.get())?
        };
        let definition = HeapRootedWord::new(self.ctx, definition)?;
        let tail = make_cons(self.ctx, self.runtime, name.get(), definition.get())?;
        let tail = HeapRootedWord::new(self.ctx, tail)?;
        let entry = make_cons(self.ctx, self.runtime, keyword.get(), tail.get())?;
        let entry = HeapRootedWord::new(self.ctx, entry)?;
        let outer = self.environment_object();
        let environment = make_cons(self.ctx, self.runtime, entry.get(), outer)?;
        self.local_definitions
            .push(HeapRootedWord::new(self.ctx, environment)?);
        Ok(())
    }

    /// Compile the expander of the `macrolet` definition
    /// `(name lambda-list . body)` in the current lexical environment.
    ///
    /// Without a macro caller there is nothing to compile it with, and only a
    /// call of the macro fails.
    pub(crate) fn compile_local_macro(
        &mut self,
        name: &SymbolRef,
        definition: Word,
    ) -> Result<Option<HeapRootedWord>, FrontError> {
        let Some(caller) = self.caller.as_mut() else {
            return Ok(None);
        };
        let lambda = caller.local_macro_lambda(self.ctx, self.runtime, name, definition)?;
        // The caller compiles the expander on its own, without this
        // expansion's objects, so its constants must be self-contained.
        let expander = self.expand_by_value(lambda)?;
        let Some(caller) = self.caller.as_mut() else {
            return Ok(None);
        };
        let function = caller.compile_local_macro(self.ctx, self.runtime, name, &expander)?;
        Ok(Some(HeapRootedWord::new(self.ctx, function)?))
    }

    /// Bind a `macrolet` macro and record its environment entry.
    pub(crate) fn define_local_macro(
        &mut self,
        name: SymbolRef,
        definition: Word,
        function: Option<HeapRootedWord>,
    ) -> Result<(), FrontError> {
        let symbol = car(self.ctx, definition)?;
        let expander = function.as_ref().map_or(Word::NIL, HeapRootedWord::get);
        let entry = make_cons(self.ctx, self.runtime, symbol, expander)?;
        self.define_local(LocalKind::Macro, entry)?;
        self.env.bind_macro(MacroBinding {
            name,
            function: function.map(Rc::new),
        });
        Ok(())
    }

    /// Bind the variable `symbol`, whose name is `name`, in the innermost scope.
    ///
    /// A binding that hides a symbol macro is also recorded as an environment
    /// entry, so that a macro function does not expand the name.
    pub(crate) fn bind_local_variable(
        &mut self,
        symbol: &HeapRootedWord,
        name: &SymbolRef,
        is_special: bool,
    ) -> Result<(), FrontError> {
        if self.names_symbol_macro(name, symbol.get())? {
            let entry = make_cons(self.ctx, self.runtime, symbol.get(), Word::NIL)?;
            self.define_local(LocalKind::Variable, entry)?;
        }
        if is_special {
            self.env.bind_special(name.clone());
        } else {
            self.env.bind_variable(name.clone(), None);
        }
        Ok(())
    }

    /// The environment object for a macro call at the current position.
    pub(super) fn environment_object(&self) -> Word {
        self.local_definitions
            .last()
            .map_or(Word::NIL, HeapRootedWord::get)
    }
}
