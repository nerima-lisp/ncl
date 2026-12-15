//! Expansion of compound function names.

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;
use ncl_compiler_front::{Expr, FrontError, Literal, Operator, SymbolRef};
use ncl_object::Word;

#[test]
fn setf_function_names_expand_to_global_fdefinition_calls() {
    let mut fixture = Fixture::new();
    let setf = fixture.cl("SETF");
    let name = fixture.user("ACCESSOR");
    for (value, expected) in [
        (
            name,
            Literal::Symbol(SymbolRef::interned("COMMON-LISP-USER", "ACCESSOR")),
        ),
        (Word::NIL, Literal::Nil),
        (fixture.cl("T"), Literal::T),
    ] {
        let designator = fixture.list(&[setf, value]);
        let form = fixture.form("FUNCTION", &[designator]);
        let expr = fixture
            .expand(form)
            .unwrap_or_else(|error| panic!("expand: {error:?}"));
        let Expr::Call {
            operator: Operator::GlobalName(name),
            arguments,
        } = expr
        else {
            panic!("expected global call");
        };
        assert!(name.is_common_lisp("FDEFINITION"));
        let expected_name = Literal::Cons(
            Box::new(Literal::Symbol(SymbolRef::interned("COMMON-LISP", "SETF"))),
            Box::new(Literal::Cons(Box::new(expected), Box::new(Literal::Nil))),
        );
        assert_eq!(arguments, vec![Expr::Constant(expected_name)]);
    }
}

#[test]
fn malformed_compound_function_names_are_rejected() {
    let mut fixture = Fixture::new();
    let setf = fixture.cl("SETF");
    let name = fixture.user("ACCESSOR");
    let other = fixture.user("OTHER");
    for elements in [
        vec![setf],
        vec![setf, Word::fixnum(7)],
        vec![setf, name, other],
        vec![other, name],
    ] {
        let designator = fixture.list(&elements);
        let form = fixture.form("FUNCTION", &[designator]);
        assert!(matches!(
            fixture.expand(form),
            Err(FrontError::MalformedForm { .. })
        ));
    }
}
