//! Association of `RESTART-CASE` restarts with the condition its form signals.

use super::handler_case::{Tree, build, call, intern, word_handle};
use crate::environment::expand_once;
use ncl_object::{Handle, Local, ObjectError, Runtime, Scope};

/// When the protected form of a `RESTART-CASE` signals a condition itself
/// (`SIGNAL`, `ERROR`, `CERROR` or `WARN`), associate the clauses' restarts
/// with that condition before signalling it. `environment` expands a protected
/// macro form first; the result holds that expansion, since returning the form
/// itself would expand nested `RESTART-CASE` forms once more at every level.
pub(super) fn associate_condition<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    protected: Handle<'ctx>,
    environment: Handle<'ctx>,
    tokens: &[Handle<'ctx>],
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let mut protected = protected;
    loop {
        let form = scope.get(protected).as_word();
        let environment = scope.get(environment).as_word();
        let Some(expansion) = expand_once(scope.context_mut(), runtime, form, environment)? else {
            break;
        };
        protected = word_handle(scope, expansion);
    }
    let protected_word = scope.get(protected).as_word();
    if !protected_word.is_cons() {
        return Ok(protected);
    }
    let parts = scope.list_to_handle_vec(Local::from_word(protected_word))?;
    let parts = parts.as_slice();
    let Some((head, operands)) = parts.split_first() else {
        return Ok(protected);
    };
    // The operators are compared by identity: a program may shadow these names.
    let mut signaling = None;
    for (operator, default_class) in [
        ("SIGNAL", "SIMPLE-CONDITION"),
        ("ERROR", "SIMPLE-ERROR"),
        ("CERROR", "SIMPLE-ERROR"),
        ("WARN", "SIMPLE-WARNING"),
    ] {
        let symbol = intern(scope, runtime, operator)?;
        if scope.get(symbol).as_word() == scope.get(*head).as_word() {
            signaling = Some((operator, default_class));
        }
    }
    let Some((operator, default_class)) = signaling else {
        return Ok(protected);
    };
    let (continue_format, operands) = if operator == "CERROR" {
        let Some((first, rest)) = operands.split_first() else {
            return Ok(protected);
        };
        (Some(*first), rest)
    } else {
        (None, operands)
    };
    let Some((datum, arguments)) = operands.split_first() else {
        return Ok(protected);
    };
    let [continue_variable, datum_variable, list_variable, condition] =
        super::handler_case::fresh_all(scope, runtime)?;
    let binding = |variable, value| Tree::List(vec![Tree::Held(variable), value]);
    let mut bindings = Vec::new();
    if let Some(continue_format) = continue_format {
        bindings.push(binding(continue_variable, Tree::Held(continue_format)));
    }
    bindings.push(binding(datum_variable, Tree::Held(*datum)));
    bindings.push(binding(
        list_variable,
        call("LIST", arguments.iter().copied().map(Tree::Held).collect()),
    ));
    bindings.push(binding(
        condition,
        call(
            "APPLY",
            vec![
                call("FUNCTION", vec![Tree::Symbol("NCL-EXT::COERCE-CONDITION")]),
                call("QUOTE", vec![Tree::Symbol(default_class)]),
                Tree::Held(datum_variable),
                Tree::Held(list_variable),
            ],
        ),
    ));
    let signal = if continue_format.is_some() {
        call(
            "APPLY",
            vec![
                call("FUNCTION", vec![Tree::Symbol("CERROR")]),
                Tree::Held(continue_variable),
                Tree::Held(condition),
                Tree::Held(list_variable),
            ],
        )
    } else {
        call(operator, vec![Tree::Held(condition)])
    };
    let associate = call(
        "NCL-EXT::ASSOCIATE-RESTARTS",
        vec![
            Tree::Held(condition),
            call("LIST", tokens.iter().copied().map(Tree::Held).collect()),
        ],
    );
    let expansion = call("LET*", vec![Tree::List(bindings), associate, signal]);
    build(scope, runtime, &expansion)
}
