//! Which lambda lists take their keyword arguments as declared parameters.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::lower_toplevel;
use ncl_ir::{Function, OpKind, verify};
use ncl_object::Word;

fn lower_lambda(fx: &mut Fixture, parameters: &[Word]) -> Function {
    let parameters = fx.list(parameters);
    let lambda = fx.form("LAMBDA", &[parameters, Word::NIL]);
    let expr = fx.expand(lambda).expect("expand");
    let mut lowered = lower_toplevel(&expr).expect("lower");
    let function = lowered.nested.pop().expect("the lambda");
    verify(&function).expect("lowered function verifies");
    function
}

fn numbered(fx: &mut Fixture, prefix: &str, count: usize) -> Vec<Word> {
    (0..count)
        .map(|index| fx.user(&format!("{prefix}{index}")))
        .collect()
}

fn calls(function: &Function, helper: &str) -> bool {
    function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .any(|op| matches!(&op.kind, OpKind::Builtin { name, .. } if name == helper))
}

#[test]
fn keyword_pairs_follow_the_positional_parameters() {
    for (keys, words) in [(1, 2), (2, 4), (4, 8), (5, 8), (8, 8), (9, 0)] {
        let mut fx = Fixture::new();
        let mut parameters = numbered(&mut fx, "R", 1);
        parameters.push(fx.cl("&OPTIONAL"));
        parameters.extend(numbered(&mut fx, "O", 1));
        parameters.push(fx.cl("&KEY"));
        parameters.extend(numbered(&mut fx, "K", keys));

        let function = lower_lambda(&mut fx, &parameters);

        assert_eq!(function.params.len(), 3 + words, "{keys} keywords");
        for helper in [
            "make-rest-list",
            "check-keywords",
            "keyword-value",
            "keyword-supplied-p",
        ] {
            assert!(calls(&function, helper), "{keys} keywords: {helper}");
        }
    }
}

#[test]
fn a_rest_parameter_leaves_the_keywords_to_the_argument_list() {
    let mut fx = Fixture::new();
    let parameters = [
        fx.cl("&REST"),
        fx.user("ALL"),
        fx.cl("&KEY"),
        fx.user("K"),
        fx.cl("&ALLOW-OTHER-KEYS"),
    ];
    assert_eq!(lower_lambda(&mut fx, &parameters).params.len(), 1);
}

#[test]
fn a_keyword_that_an_absent_argument_would_match_is_not_compared_in_line() {
    let mut fx = Fixture::new();
    let name = fx.user("N");
    let pair = fx.list(&[Word::NIL, name]);
    let specifier = fx.list(&[pair]);
    let parameters = [fx.cl("&KEY"), specifier];
    assert_eq!(lower_lambda(&mut fx, &parameters).params.len(), 1);
}

#[test]
fn an_empty_keyword_section_declares_no_pairs() {
    let mut fx = Fixture::new();
    let parameters = [fx.cl("&KEY")];
    let function = lower_lambda(&mut fx, &parameters);
    assert_eq!(function.params.len(), 1);
    assert!(calls(&function, "check-keywords"));
}

#[test]
fn keyword_pairs_beyond_the_index_range_are_not_declared() {
    for (required, params) in [(253, 256), (254, 255)] {
        let mut fx = Fixture::new();
        let mut parameters = numbered(&mut fx, "R", required);
        parameters.push(fx.cl("&KEY"));
        parameters.push(fx.user("K"));
        let function = lower_lambda(&mut fx, &parameters);
        assert_eq!(function.params.len(), params, "{required} required");
    }
}
