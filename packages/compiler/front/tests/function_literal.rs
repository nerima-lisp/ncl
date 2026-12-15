//! Function objects in evaluated and quoted forms.
#![expect(clippy::unwrap_used, reason = "Fixture construction must succeed.")]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;
use ncl_compiler_front::{Expr, FrontError};
use ncl_object::{Word, make_closure, make_code_object, symbol_offset};

#[test]
fn function_literals_require_a_matching_unshadowed_global_binding() {
    let mut f = Fixture::new();
    let name = f.user("LITERAL-FUNCTION");
    let code = make_code_object(
        &mut f.ctx,
        &f.runtime,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    let named = make_closure(&mut f.ctx, &f.runtime, 1, name, Word::NIL, code, &[])
        .unwrap()
        .as_word();
    let unnamed = make_closure(&mut f.ctx, &f.runtime, 1, Word::NIL, Word::NIL, code, &[])
        .unwrap()
        .as_word();
    f.ctx
        .write_object_slot(name, symbol_offset::FUNCTION, named)
        .unwrap();
    assert!(matches!(
        f.expand(named),
        Ok(Expr::Function(ncl_compiler_front::ast::FunctionDesignator::Name(symbol)))
            if symbol.name == "LITERAL-FUNCTION"
    ));
    assert!(matches!(
        f.expand(unnamed),
        Err(FrontError::UnsupportedLiteral)
    ));
    let quoted = f.form("QUOTE", &[named]);
    assert!(matches!(
        f.expand(quoted),
        Ok(Expr::Constant(ncl_compiler_front::Literal::GlobalFunction(
            _
        )))
    ));
    let quoted_unnamed = f.form("QUOTE", &[unnamed]);
    assert!(matches!(
        f.expand(quoted_unnamed),
        Err(FrontError::UnsupportedLiteral)
    ));
    let definition = f.list(&[name, Word::NIL, Word::NIL]);
    let definitions = f.list(&[definition]);
    for operator in ["FLET", "LABELS"] {
        let shadowed = f.form(operator, &[definitions, named]);
        assert!(
            matches!(f.expand(shadowed), Err(FrontError::UnsupportedLiteral)),
            "{operator}"
        );
    }
    f.ctx
        .write_object_slot(name, symbol_offset::FUNCTION, unnamed)
        .unwrap();
    assert!(matches!(
        f.expand(quoted),
        Err(FrontError::UnsupportedLiteral)
    ));
    assert!(matches!(
        f.expand(named),
        Err(FrontError::UnsupportedLiteral)
    ));
}

#[test]
fn function_literals_reject_invalid_names_and_malformed_symbols() {
    let mut f = Fixture::new();
    let code = make_code_object(
        &mut f.ctx,
        &f.runtime,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    let invalid_name = make_closure(
        &mut f.ctx,
        &f.runtime,
        1,
        Word::fixnum(42),
        Word::NIL,
        code,
        &[],
    )
    .unwrap()
    .as_word();
    assert!(matches!(
        f.expand(invalid_name),
        Err(FrontError::UnsupportedLiteral)
    ));
    let malformed_symbol =
        ncl_object::make_symbol(&mut f.ctx, &f.runtime, Word::fixnum(7)).unwrap();
    let malformed_function = make_closure(
        &mut f.ctx,
        &f.runtime,
        1,
        malformed_symbol,
        Word::NIL,
        code,
        &[],
    )
    .unwrap()
    .as_word();
    f.ctx
        .write_object_slot(
            malformed_symbol,
            symbol_offset::FUNCTION,
            malformed_function,
        )
        .unwrap();
    assert!(matches!(
        f.expand(malformed_function),
        Err(FrontError::Object(_))
    ));
}

#[test]
fn simple_function_literals_resolve_by_name() {
    let mut f = Fixture::new();
    let name = f.user("SIMPLE-FUNCTION-LITERAL");
    let code = make_code_object(
        &mut f.ctx,
        &f.runtime,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    let function = ncl_object::make_simple_fun(&mut f.ctx, &f.runtime, 1, name, Word::NIL, code)
        .unwrap()
        .as_word();
    f.ctx
        .write_object_slot(name, symbol_offset::FUNCTION, function)
        .unwrap();
    assert!(matches!(f.expand(function), Ok(Expr::Function(_))));
}

#[test]
fn uninterned_function_names_are_rejected() {
    let mut f = Fixture::new();
    let text = f.string("UNINTERNED-FUNCTION");
    let name = ncl_object::make_symbol(&mut f.ctx, &f.runtime, text).unwrap();
    let code = make_code_object(
        &mut f.ctx,
        &f.runtime,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    let function = make_closure(&mut f.ctx, &f.runtime, 1, name, Word::NIL, code, &[])
        .unwrap()
        .as_word();
    f.ctx
        .write_object_slot(name, symbol_offset::FUNCTION, function)
        .unwrap();
    let quoted = f.form("QUOTE", &[function]);
    assert!(matches!(
        f.expand(quoted),
        Err(FrontError::UnsupportedLiteral)
    ));
    assert!(matches!(
        f.expand(function),
        Err(FrontError::UnsupportedLiteral)
    ));
}

#[test]
fn captured_closures_are_rejected_even_when_globally_bound() {
    let mut f = Fixture::new();
    let name = f.user("CAPTURED-FUNCTION");
    let code = make_code_object(
        &mut f.ctx,
        &f.runtime,
        0,
        0,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )
    .unwrap();
    let closure = make_closure(
        &mut f.ctx,
        &f.runtime,
        1,
        name,
        Word::NIL,
        code,
        &[Word::fixnum(1)],
    )
    .unwrap()
    .as_word();
    f.ctx
        .write_object_slot(name, symbol_offset::FUNCTION, closure)
        .unwrap();
    let quoted = f.form("QUOTE", &[closure]);
    assert!(matches!(
        f.expand(quoted),
        Err(FrontError::UnsupportedLiteral)
    ));
    assert!(matches!(
        f.expand(closure),
        Err(FrontError::UnsupportedLiteral)
    ));
}
