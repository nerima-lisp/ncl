//! Expansion of compound function names.

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;
use ncl_compiler_front::{Expr, FrontError, FunctionDesignator, Literal, Operator, SymbolRef};
use ncl_object::{Word, make_cons};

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

#[test]
fn local_setf_functions_shadow_the_global_one_inside_an_implicit_block() {
    let mut fixture = Fixture::new();
    let setf = fixture.cl("SETF");
    let name = fixture.user("ACCESSOR");
    let designator = fixture.list(&[setf, name]);
    let definition = fixture.list(&[designator, Word::NIL, Word::fixnum(1)]);
    let definitions = fixture.list(&[definition]);
    let reference = fixture.form("FUNCTION", &[designator]);
    for operator in ["FLET", "LABELS"] {
        let form = fixture.form(operator, &[definitions, reference]);
        let (definitions, body) = match fixture
            .expand(form)
            .unwrap_or_else(|error| panic!("expand: {error:?}"))
        {
            Expr::Flet {
                definitions, body, ..
            }
            | Expr::Labels {
                definitions, body, ..
            } => (definitions, body),
            other => panic!("expected local functions, got {other:?}"),
        };
        let [definition] = definitions.as_slice() else {
            panic!("expected one definition");
        };
        assert!(definition.name.is_uninterned());
        assert_eq!(
            body,
            vec![Expr::Function(FunctionDesignator::Name(
                definition.name.clone()
            ))]
        );
        assert!(matches!(
            definition.lambda.body.as_slice(),
            [Expr::Block { name, .. }]
                if *name == SymbolRef::interned("COMMON-LISP-USER", "ACCESSOR")
        ));
    }
}

#[test]
fn flet_definitions_do_not_see_their_siblings() {
    let mut fixture = Fixture::new();
    let setf = fixture.cl("SETF");
    let name = fixture.user("ACCESSOR");
    let designator = fixture.list(&[setf, name]);
    let first = fixture.list(&[designator, Word::NIL]);
    let reference = fixture.form("FUNCTION", &[designator]);
    let second_name = fixture.user("G");
    let second = fixture.list(&[second_name, Word::NIL, reference]);
    let definitions = fixture.list(&[first, second]);
    let form = fixture.form("FLET", &[definitions]);
    let expr = fixture
        .expand(form)
        .unwrap_or_else(|error| panic!("expand: {error:?}"));
    let Expr::Flet { definitions, .. } = expr else {
        panic!("expected flet");
    };
    let body = definitions.get(1).map(|definition| &definition.lambda.body);
    assert!(
        matches!(
            body.and_then(|body| body.first()),
            Some(Expr::Block { body, .. })
                if matches!(body.first(), Some(Expr::Call { operator: Operator::GlobalName(_), .. }))
        ),
        "{body:?}"
    );
}

#[test]
fn malformed_local_function_names_are_rejected() {
    let mut fixture = Fixture::new();
    let setf = fixture.cl("SETF");
    let name = fixture.user("ACCESSOR");
    let other = fixture.user("OTHER");
    let not_setf = fixture.list(&[other, name]);
    let short = fixture.list(&[setf]);
    for designator in [Word::fixnum(7), not_setf, short] {
        let definition = fixture.list(&[designator, Word::NIL]);
        let definitions = fixture.list(&[definition]);
        for operator in ["FLET", "LABELS"] {
            let form = fixture.form(operator, &[definitions]);
            assert!(matches!(
                fixture.expand(form),
                Err(FrontError::MalformedForm { .. })
            ));
        }
    }
}

#[test]
fn a_function_designator_needs_one_proper_name() {
    let mut fixture = Fixture::new();
    let setf = fixture.cl("SETF");
    let name = fixture.user("ACCESSOR");
    let dotted = make_cons(&mut fixture.ctx, &fixture.runtime, setf, name)
        .unwrap_or_else(|error| panic!("cons: {error:?}"));
    let malformed = fixture.form("FUNCTION", &[dotted]);
    let missing = fixture.form("FUNCTION", &[]);
    for form in [malformed, missing] {
        assert!(fixture.expand(form).is_err());
    }
}
