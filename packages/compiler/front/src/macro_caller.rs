//! The trait the front end uses to call macro functions.

use ncl_object::{Runtime, ThreadContext, Word};

use crate::ast::Expr;
use crate::error::FrontError;
use crate::symbols::SymbolRef;

/// Calls macro functions during expansion.
///
/// The front end never reverse-depends on the runtime: `ncl-runtime` (Wave 3)
/// implements this trait and hands the implementation to the expander. A mock
/// implementation is enough to exercise the expander's macro paths.
pub trait MacroCaller {
    /// Expand one macro form.
    ///
    /// `form` is the whole macro call whose head is `name`, and `environment`
    /// the lexical environment object of the call, `NIL` when no local
    /// definition is in scope. The returned word is the expansion.
    ///
    /// # Errors
    ///
    /// Returns [`FrontError::MacroExpansion`] when the macro signals or the
    /// runtime cannot call it.
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        form: Word,
        environment: Word,
    ) -> Result<Word, FrontError>;

    /// Expand a type specifier in a declaration when the runtime supports
    /// definition-time type expanders.
    ///
    /// The default preserves the type form for front ends without a runtime
    /// type registry.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the runtime type expander cannot be called.
    fn expand_type_specifier(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        specifier: Word,
    ) -> Result<Word, FrontError> {
        let _ = (ctx, runtime);
        Ok(specifier)
    }

    /// Warn when the symbol `name` heads a declaration but identifies neither
    /// a type nor a proclaimed declaration.
    ///
    /// The default accepts every name for front ends without a runtime type
    /// registry.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when a handler of the warning transfers control
    /// or fails.
    fn check_declaration_name(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
    ) -> Result<(), FrontError> {
        let _ = (ctx, runtime, name);
        Ok(())
    }

    /// Build the expander of a `macrolet` definition as a lambda expression.
    ///
    /// `definition` is `(name lambda-list . body)`. The lambda takes the whole
    /// macro call and the lexical environment object of the call. The front end
    /// expands it where the `macrolet` form stands and hands the result to
    /// [`Self::compile_local_macro`].
    ///
    /// The three local macro methods belong together. Their defaults report
    /// that the capability is unavailable, so a `macrolet` form fails loudly
    /// under a caller that cannot run its expanders.
    ///
    /// # Errors
    ///
    /// Returns [`FrontError::MacroExpansion`] when the definition is malformed,
    /// and by default.
    fn local_macro_lambda(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        definition: Word,
    ) -> Result<Word, FrontError> {
        let _ = (ctx, runtime, definition);
        Err(local_macros_unavailable(name))
    }

    /// Compile the expanded lambda of a `macrolet` definition to a function.
    ///
    /// # Errors
    ///
    /// Returns [`FrontError::MacroExpansion`] when the expander cannot be
    /// compiled, and by default.
    fn compile_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        expander: &Expr,
    ) -> Result<Word, FrontError> {
        let _ = (ctx, runtime, expander);
        Err(local_macros_unavailable(name))
    }

    /// Expand a call of a `macrolet` macro with its compiled `function`.
    ///
    /// # Errors
    ///
    /// Returns a [`FrontError`] when the expander signals or the runtime cannot
    /// call it, and [`FrontError::MacroExpansion`] by default.
    fn call_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        function: Word,
        form: Word,
        environment: Word,
    ) -> Result<Word, FrontError> {
        let _ = (ctx, runtime, function, form, environment);
        Err(local_macros_unavailable(name))
    }
}

fn local_macros_unavailable(name: &SymbolRef) -> FrontError {
    FrontError::MacroExpansion {
        name: name.clone(),
        detail: "local macro expansion is not available".to_owned(),
    }
}
