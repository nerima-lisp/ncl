//! Malformed lambda lists, special forms, and places are refused.

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::{FrontError, LambdaListKind, MacroCaller, SymbolRef};
use ncl_object::{Runtime, ThreadContext, Word, make_cons, set_symbol_macro};

fn dotted(f: &mut Fixture, head: Word, tail: Word) -> Word {
    make_cons(&mut f.ctx, &f.runtime, head, tail).unwrap_or_else(|error| panic!("cons: {error:?}"))
}

/// Expands every global macro call to `NIL`.
struct NilCaller;

impl MacroCaller for NilCaller {
    fn call_macro(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
        _name: &SymbolRef,
        _form: Word,
        _environment: Word,
    ) -> Result<Word, FrontError> {
        Ok(Word::NIL)
    }
}

#[test]
fn misplaced_and_unknown_lambda_list_keywords_are_refused() {
    let mut f = Fixture::new();
    let (optional, rest) = (f.cl("&OPTIONAL"), f.cl("&REST"));
    let (whole, key) = (f.cl("&WHOLE"), f.cl("&KEY"));
    let unknown = f.user("&NO-SUCH-KEYWORD");

    let form = f.list(&[rest, optional]);
    let parsed = f.lambda_list(form, LambdaListKind::Ordinary);
    assert!(
        matches!(parsed, Err(FrontError::LambdaListOrder { .. })),
        "{parsed:?}"
    );

    let form = f.list(&[unknown]);
    let parsed = f.lambda_list(form, LambdaListKind::Ordinary);
    assert!(
        matches!(parsed, Err(FrontError::UnknownLambdaListKeyword { .. })),
        "{parsed:?}"
    );

    let form = f.list(&[whole]);
    let parsed = f.lambda_list(form, LambdaListKind::Macro);
    assert!(
        matches!(parsed, Err(FrontError::WrongNumberOfForms { .. })),
        "{parsed:?}"
    );

    let name = f.keyword("K");
    let without_variable = f.list(&[name]);
    let specifier = f.list(&[without_variable]);
    let form = f.list(&[key, specifier]);
    let parsed = f.lambda_list(form, LambdaListKind::Ordinary);
    assert!(
        matches!(parsed, Err(FrontError::MalformedDeclaration { .. })),
        "{parsed:?}"
    );
}

#[test]
fn malformed_bindings_are_refused() {
    let mut f = Fixture::new();
    let a = f.user("A");
    let one = Word::fixnum(1);
    let two_values = f.list(&[a, one, one]);
    let dotted_binding = dotted(&mut f, a, one);
    let numeric_name = f.list(&[one, one]);
    for binding in [two_values, dotted_binding, numeric_name, one] {
        let bindings = f.list(&[binding]);
        let form = f.form("LET", &[bindings]);
        let expanded = f.expand(form);
        assert!(expanded.is_err(), "{expanded:?}");
    }

    let lambda_list = dotted(&mut f, one, one);
    let definition = f.list(&[a, lambda_list]);
    let definitions = f.list(&[definition]);
    let form = f.form("FLET", &[definitions]);
    let expanded = f.expand(form);
    assert!(expanded.is_err(), "{expanded:?}");
}

#[test]
fn special_forms_with_too_few_arguments_are_refused() {
    let mut f = Fixture::new();
    let integer = f.cl("INTEGER");
    let a = f.user("A");
    for (operator, arguments) in [
        ("THE", vec![integer]),
        ("MULTIPLE-VALUE-CALL", Vec::new()),
        ("MULTIPLE-VALUE-PROG1", Vec::new()),
        ("SETQ", vec![a]),
    ] {
        let form = f.form(operator, &arguments);
        let expanded = f.expand(form);
        assert!(
            matches!(expanded, Err(FrontError::WrongNumberOfForms { .. })),
            "{operator}: {expanded:?}"
        );
    }
}

#[test]
fn a_typed_place_without_a_symbol_macro_is_kept() {
    let mut f = Fixture::new();
    let integer = f.cl("INTEGER");
    let a = f.user("A");
    let place = f.form("THE", &[integer, a]);
    let form = f.form("SETF", &[place, Word::fixnum(1)]);
    let expanded = f.expand(form);
    assert!(expanded.is_ok(), "{expanded:?}");
}

#[test]
fn places_that_cannot_be_followed_are_refused() {
    let mut f = Fixture::new();
    let (a, b) = (f.user("A"), f.user("B"));
    let integer = f.cl("INTEGER");
    let one = Word::fixnum(1);
    let first = f.list(&[a, b]);
    let second = f.list(&[b, a]);
    let cycle = f.list(&[first, second]);
    let typed = f.form("THE", &[integer, a]);
    let the = f.cl("THE");
    let improper = dotted(&mut f, the, one);

    for (operator, place) in [
        ("SETQ", a),
        ("SETF", a),
        ("SETF", typed),
        ("SETF", improper),
    ] {
        let assignment = f.form(operator, &[place, one]);
        let form = f.form("SYMBOL-MACROLET", &[cycle, assignment]);
        let expanded = f.expand(form);
        assert!(expanded.is_err(), "{operator}: {expanded:?}");
    }
}

#[test]
fn a_typed_symbol_macro_place_is_assigned_through_setf() {
    let mut f = Fixture::new();
    f.cl("SETF");
    let integer = f.cl("INTEGER");
    let (a, v) = (f.user("A"), f.user("V"));
    let typed = f.form("THE", &[integer, v]);
    let definition = f.list(&[a, typed]);
    let definitions = f.list(&[definition]);
    let assignment = f.form("SETQ", &[a, Word::fixnum(1)]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, assignment]);
    let expanded = f.expand(form);
    assert!(expanded.is_ok(), "{expanded:?}");
}

#[test]
fn assigning_a_symbol_macro_place_needs_setf() {
    let mut f = Fixture::new();
    let (a, v) = (f.user("A"), f.user("V"));
    let place = f.form("CAR", &[v]);
    let definition = f.list(&[a, place]);
    let definitions = f.list(&[definition]);
    let assignment = f.form("SETQ", &[a, Word::fixnum(1)]);
    let form = f.form("SYMBOL-MACROLET", &[definitions, assignment]);
    let expanded = f.expand(form);
    assert!(
        matches!(expanded, Err(FrontError::MalformedForm { .. })),
        "{expanded:?}"
    );
}

#[test]
fn setf_places_that_cannot_be_followed_are_refused() {
    let mut f = Fixture::new();
    let setf = f.cl("SETF");
    set_symbol_macro(&mut f.ctx, setf, true)
        .unwrap_or_else(|error| panic!("macro flag: {error:?}"));
    let (a, b) = (f.user("A"), f.user("B"));
    let integer = f.cl("INTEGER");
    let one = Word::fixnum(1);
    let first = f.list(&[a, b]);
    let second = f.list(&[b, a]);
    let cycle = f.list(&[first, second]);
    let typed = f.form("THE", &[integer, a]);
    let the = f.cl("THE");
    let improper = dotted(&mut f, the, one);

    for place in [a, typed, improper] {
        let assignment = f.form("SETF", &[place, one]);
        let form = f.form("SYMBOL-MACROLET", &[cycle, assignment]);
        let expanded = f.expand_with(form, &mut NilCaller);
        assert!(expanded.is_err(), "{place:?}: {expanded:?}");
    }
}
