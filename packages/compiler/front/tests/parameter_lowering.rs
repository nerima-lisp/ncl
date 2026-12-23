//! Lowering of lambda parameters at the encoding limit, with failing defaults,
//! and with defaults that leave the function.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::{LowerError, lower_toplevel};
use ncl_ir::{Terminator, verify};
use ncl_object::Word;

fn variables(fx: &mut Fixture, count: usize) -> Vec<Word> {
    (0..count)
        .map(|index| fx.user(&format!("P{index}")))
        .collect()
}

/// A lambda whose last required parameter does not fit an argument index.
fn too_wide_lambda(fx: &mut Fixture) -> Word {
    let parameters = variables(fx, 256);
    let parameters = fx.list(&parameters);
    fx.form("LAMBDA", &[parameters, Word::NIL])
}

fn assert_parameter_index_error(fx: &mut Fixture, form: Word) {
    let expr = fx.expand(form).expect("expand");
    let error = lower_toplevel(&expr).expect_err("the parameter index overflows");
    assert!(
        matches!(&error, LowerError::Ir { detail } if detail == "parameter index exceeds 255"),
        "{error:?}"
    );
}

#[test]
fn a_required_parameter_beyond_the_index_range_is_rejected() {
    let mut fx = Fixture::new();
    let lambda = too_wide_lambda(&mut fx);
    assert_parameter_index_error(&mut fx, lambda);
}

#[test]
fn an_optional_parameter_beyond_the_index_range_is_rejected() {
    let mut fx = Fixture::new();
    let mut parameters = variables(&mut fx, 255);
    parameters.push(fx.cl("&OPTIONAL"));
    parameters.push(fx.user("LAST"));
    let parameters = fx.list(&parameters);
    let lambda = fx.form("LAMBDA", &[parameters, Word::NIL]);
    assert_parameter_index_error(&mut fx, lambda);
}

#[test]
fn a_capture_beyond_the_index_range_is_rejected() {
    let mut fx = Fixture::new();
    let names = variables(&mut fx, 257);
    let bindings = fx.list(&names);
    let body = fx.form("LIST", &names);
    let lambda = fx.form("LAMBDA", &[Word::NIL, body]);
    let form = fx.form("LET", &[bindings, lambda]);
    assert_parameter_index_error(&mut fx, form);
}

#[test]
fn a_default_that_does_not_lower_fails_the_lambda() {
    for keyword in ["&OPTIONAL", "&KEY", "&AUX"] {
        let mut fx = Fixture::new();
        let marker = fx.cl(keyword);
        let name = fx.user("X");
        let default = too_wide_lambda(&mut fx);
        let specifier = fx.list(&[name, default]);
        let parameters = fx.list(&[marker, specifier]);
        let lambda = fx.form("LAMBDA", &[parameters, name]);
        assert_parameter_index_error(&mut fx, lambda);
    }
}

#[test]
fn a_default_may_leave_the_enclosing_block() {
    for keyword in ["&OPTIONAL", "&KEY", "&AUX"] {
        let mut fx = Fixture::new();
        let marker = fx.cl(keyword);
        let block = fx.user("B");
        let name = fx.user("X");
        let exit = fx.form("RETURN-FROM", &[block, Word::NIL]);
        let specifier = fx.list(&[name, exit]);
        let parameters = fx.list(&[marker, specifier]);
        let lambda = fx.form("LAMBDA", &[parameters, name]);
        let form = fx.form("BLOCK", &[block, lambda]);

        let expr = fx.expand(form).expect("expand");
        let lowered = lower_toplevel(&expr).expect("lower");

        for function in std::iter::once(&lowered.entry).chain(&lowered.nested) {
            verify(function).expect("lowered function verifies");
        }
        assert!(
            lowered.nested.iter().any(|function| {
                function
                    .blocks
                    .iter()
                    .any(|block| matches!(block.terminator, Terminator::Throw { .. }))
            }),
            "{keyword} default exits through a throw"
        );
    }
}
