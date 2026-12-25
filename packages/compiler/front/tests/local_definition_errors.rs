//! Malformed binding forms and failing calls under local definitions.

#[path = "support/forms.rs"]
mod forms;

use forms::{Fixture, list};

use ncl_compiler_front::{Expr, FrontError, MacroCaller, SymbolRef};
use ncl_object::{Runtime, ThreadContext, Word};

/// A caller that expands global macros only.
struct GlobalOnly;

impl MacroCaller for GlobalOnly {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(list(ctx, runtime, &[]))
    }
}

/// A caller that leaves one step of a local macro to the default methods.
struct UpTo(Step);

#[derive(PartialEq, PartialOrd)]
enum Step {
    Lambda,
    Compile,
}

impl MacroCaller for UpTo {
    fn call_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        form: Word,
        environment: Word,
    ) -> Result<Word, FrontError> {
        GlobalOnly.call_macro(ctx, runtime, name, form, environment)
    }

    fn local_macro_lambda(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        _name: &SymbolRef,
        _definition: Word,
    ) -> Result<Word, FrontError> {
        let lambda = forms::intern(ctx, runtime, "COMMON-LISP", "LAMBDA");
        Ok(list(ctx, runtime, &[lambda, Word::NIL]))
    }

    fn compile_local_macro(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &SymbolRef,
        expander: &Expr,
    ) -> Result<Word, FrontError> {
        if self.0 >= Step::Compile {
            return Ok(Word::NIL);
        }
        GlobalOnly.compile_local_macro(ctx, runtime, name, expander)
    }
}

/// `(macrolet ((m () 1)) (m))`.
fn local_macro_call(f: &mut Fixture) -> Word {
    let m = f.user("M");
    let definition = f.list(&[m, Word::NIL, Word::fixnum(1)]);
    let definitions = f.list(&[definition]);
    let call = f.list(&[m]);
    f.form("MACROLET", &[definitions, call])
}

#[test]
fn a_local_macro_call_needs_a_caller_that_expands_it() {
    let mut f = Fixture::new();
    let form = local_macro_call(&mut f);
    assert!(matches!(
        f.expand(form),
        Err(FrontError::MacroExpansion { .. })
    ));
    let form = local_macro_call(&mut f);
    assert!(matches!(
        f.expand_with(form, &mut GlobalOnly),
        Err(FrontError::MacroExpansion { .. })
    ));
}

#[test]
fn every_local_macro_step_is_unavailable_by_default() {
    let mut f = Fixture::new();
    for step in [Step::Lambda, Step::Compile] {
        let form = local_macro_call(&mut f);
        assert!(matches!(
            f.expand_with(form, &mut UpTo(step)),
            Err(FrontError::MacroExpansion { detail, .. })
                if detail == "local macro expansion is not available"
        ));
    }
}

#[test]
fn an_operator_must_be_a_symbol_or_a_lambda_expression() {
    let mut f = Fixture::new();
    let name = f.user("F");
    let operator = f.list(&[name]);
    let form = f.list(&[operator]);
    assert!(matches!(
        f.expand(form),
        Err(FrontError::InvalidOperator { .. })
    ));
}

#[test]
fn a_bad_argument_of_a_local_function_call_is_reported() {
    let mut f = Fixture::new();
    let name = f.user("F");
    let definition = f.list(&[name, Word::NIL]);
    let definitions = f.list(&[definition]);
    let argument = f.form("QUOTE", &[]);
    let call = f.list(&[name, argument]);
    let form = f.form("FLET", &[definitions, call]);
    assert!(f.expand(form).is_err());
}

#[test]
fn binding_forms_require_their_definition_list() {
    let mut f = Fixture::new();
    for operator in [
        "LET",
        "FLET",
        "LABELS",
        "MACROLET",
        "SYMBOL-MACROLET",
        "PROGV",
    ] {
        let form = f.form(operator, &[]);
        assert!(
            matches!(f.expand(form), Err(FrontError::WrongNumberOfForms { .. })),
            "{operator}"
        );
    }
}

#[test]
fn malformed_definitions_are_rejected() {
    let mut f = Fixture::new();
    let name = f.user("F");
    let one = Word::fixnum(1);
    let long_binding = f.list(&[name, one, one]);
    let name_only = f.list(&[name]);
    let numbered = f.list(&[one, Word::NIL]);
    for (operator, definition) in [
        ("LET", long_binding),
        ("FLET", Word::NIL),
        ("FLET", numbered),
        ("FLET", name_only),
        ("LABELS", Word::NIL),
        ("LABELS", name_only),
        ("MACROLET", Word::NIL),
        ("MACROLET", name_only),
        ("SYMBOL-MACROLET", name_only),
    ] {
        let definitions = f.list(&[definition]);
        let form = f.form(operator, &[definitions]);
        assert!(f.expand(form).is_err(), "{operator}");
    }
}

#[test]
fn declared_types_and_names_are_accepted_by_default() {
    let mut f = Fixture::new();
    let x = f.user("X");
    let derived = f.user("DERIVED");
    let unknown = f.user("UNKNOWN");
    let typed = f.form("TYPE", &[derived, x]);
    let named = f.list(&[unknown, x]);
    let declare = f.form("DECLARE", &[typed, named]);
    let form = f.form("LOCALLY", &[declare, Word::fixnum(1)]);
    assert!(f.expand_with(form, &mut GlobalOnly).is_ok());
}
