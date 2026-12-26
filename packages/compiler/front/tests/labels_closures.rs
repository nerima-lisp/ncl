//! Which sibling closures a `labels` function makes when it is entered.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::lower_toplevel;
use ncl_ir::{OpKind, verify};
use ncl_object::Word;

/// The closures made by the functions of
/// `(labels ((subject () body) (sibling () nil) (other () nil)) nil)`.
fn closures_made(body: impl FnOnce(&mut Fixture) -> Word) -> usize {
    let mut fx = Fixture::new();
    let body = body(&mut fx);
    let definitions = [
        ("SUBJECT", body),
        ("SIBLING", Word::NIL),
        ("OTHER", Word::NIL),
    ]
    .map(|(name, body)| {
        let name = fx.user(name);
        fx.list(&[name, Word::NIL, body])
    });
    let definitions = fx.list(&definitions);
    let form = fx.form("LABELS", &[definitions, Word::NIL]);
    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");
    for function in &lowered.nested {
        verify(function).expect("lowered function verifies");
    }
    lowered
        .nested
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.ops)
        .filter(|op| matches!(op.kind, OpKind::MakeClosure { .. }))
        .count()
}

fn call(fx: &mut Fixture, name: &str) -> Word {
    let name = fx.user(name);
    fx.list(&[name])
}

fn reference(fx: &mut Fixture, name: &str) -> Word {
    let name = fx.user(name);
    fx.form("FUNCTION", &[name])
}

#[test]
fn a_function_that_names_no_sibling_makes_no_closure() {
    assert_eq!(closures_made(|_| Word::NIL), 0);
    assert_eq!(closures_made(|fx| call(fx, "SUBJECT")), 0);
    assert_eq!(closures_made(|fx| reference(fx, "SUBJECT")), 0);
}

#[test]
fn a_function_makes_one_closure_for_each_sibling_it_names() {
    assert_eq!(closures_made(|fx| call(fx, "SIBLING")), 1);
    assert_eq!(closures_made(|fx| reference(fx, "SIBLING")), 1);
    assert_eq!(
        closures_made(|fx| {
            let forms = [call(fx, "SIBLING"), reference(fx, "SIBLING")];
            fx.form("PROGN", &forms)
        }),
        1
    );
    assert_eq!(
        closures_made(|fx| {
            let forms = [call(fx, "SIBLING"), call(fx, "OTHER")];
            fx.form("PROGN", &forms)
        }),
        2
    );
}

#[test]
fn a_sibling_named_only_inside_a_nested_lambda_is_made() {
    assert_eq!(
        closures_made(|fx| {
            let body = call(fx, "SIBLING");
            fx.form("LAMBDA", &[Word::NIL, body])
        }),
        2
    );
}

#[test]
fn a_shadowed_sibling_is_not_made() {
    assert_eq!(
        closures_made(|fx| {
            let name = fx.user("SIBLING");
            let definition = fx.list(&[name, Word::NIL, Word::NIL]);
            let definitions = fx.list(&[definition]);
            let body = call(fx, "SIBLING");
            fx.form("FLET", &[definitions, body])
        }),
        1
    );
}
