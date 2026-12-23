//! The shape of the argument-count check at a lambda's entry.
#![expect(
    clippy::expect_used,
    reason = "These tests use expect to identify invalid lowered fixtures."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::lower_toplevel;
use ncl_ir::{Compare, Function, OpKind, verify};
use ncl_object::Word;

/// Lower `form` and return the one function it nests.
fn nested(fx: &mut Fixture, form: Word) -> Function {
    let expr = fx.expand(form).expect("expand");
    let mut lowered = lower_toplevel(&expr).expect("lower");
    assert_eq!(lowered.nested.len(), 1, "one lambda is one function");
    let function = lowered.nested.remove(0);
    if let Err(errors) = verify(&function) {
        panic!("{} does not verify: {errors:?}\n{function}", function.name);
    }
    function
}

fn entry_ops(function: &Function) -> Vec<&OpKind> {
    let entry = function.blocks.first().expect("entry block");
    entry.ops.iter().map(|op| &op.kind).collect()
}

fn signals_wrong_argument_count(function: &Function) -> bool {
    function.blocks.iter().flat_map(|block| &block.ops).any(
        |op| matches!(&op.kind, OpKind::Builtin { name, .. } if name == "wrong-argument-count"),
    )
}

#[test]
fn a_recursive_local_function_checks_before_it_allocates() {
    let mut fx = Fixture::new();
    let name = fx.user("F");
    let argument = fx.user("X");
    let lambda_list = fx.list(&[argument]);
    let recurse = fx.list(&[name, argument]);
    let definition = fx.list(&[name, lambda_list, recurse]);
    let definitions = fx.list(&[definition]);
    let call = fx.list(&[name, Word::NIL]);
    let form = fx.form("LABELS", &[definitions, call]);

    let function = nested(&mut fx, form);

    let entry = entry_ops(&function);
    assert!(matches!(entry.first(), Some(OpKind::LoadArg { index: 0 })));
    assert!(
        !entry
            .iter()
            .any(|op| matches!(op, OpKind::MakeClosure { .. }))
    );
    assert!(signals_wrong_argument_count(&function));
}

#[test]
fn a_lone_rest_parameter_accepts_any_count() {
    let mut fx = Fixture::new();
    let lambda = fx.cl("LAMBDA");
    let rest = fx.cl("&REST");
    let name = fx.user("R");
    let lambda_list = fx.list(&[rest, name]);
    let lambda_form = fx.list(&[lambda, lambda_list, name]);
    let form = fx.list(&[lambda_form]);

    let function = nested(&mut fx, form);

    assert!(!signals_wrong_argument_count(&function));
}

#[test]
fn required_parameters_alone_take_one_comparison() {
    let mut fx = Fixture::new();
    let lambda = fx.cl("LAMBDA");
    let first = fx.user("A");
    let second = fx.user("B");
    let lambda_list = fx.list(&[first, second]);
    let lambda_form = fx.list(&[lambda, lambda_list, first]);
    let form = fx.list(&[lambda_form, Word::NIL, Word::NIL]);

    let function = nested(&mut fx, form);

    let comparisons = function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .filter_map(|op| match op.kind {
            OpKind::Compare { op, .. } => Some(op),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(comparisons, [Compare::Ne]);
}
