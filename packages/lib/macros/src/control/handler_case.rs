//! `HANDLER-CASE` and `IGNORE-ERRORS`, expanded onto `HANDLER-BIND`,
//! `TAGBODY` and `BLOCK` (C1).
//!
//! A clause's handler only saves the condition and transfers to the clause's
//! tag, so the clause body runs after the protected form has unwound and
//! outside the handlers this form established.

use super::handler_bind::symbol_named;
use ncl_object::{Handle, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

pub(super) fn intern<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: &str,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let (package, symbol_name) = name
        .split_once("::")
        .map_or(("COMMON-LISP", name), |(package, symbol)| (package, symbol));
    scope.intern(runtime, package, symbol_name)
}

pub(super) fn cons_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    items: &[Handle<'ctx>],
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let mut result = scope.root(Local::from_word(Word::NIL));
    for item in items.iter().rev() {
        result = scope.make_cons(runtime, *item, result)?;
    }
    Ok(result)
}

pub(super) fn form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: &str,
    args: &[Handle<'ctx>],
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let operator = intern(scope, runtime, name)?;
    let rest = cons_list(scope, runtime, args)?;
    scope.make_cons(runtime, operator, rest)
}

pub(super) fn word_handle<'ctx>(scope: &mut Scope<'ctx>, word: Word) -> Handle<'ctx> {
    scope.root(Local::from_word(word))
}

pub(super) fn fresh<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let word = crate::fresh_symbol(scope.context_mut(), runtime)?;
    Ok(scope.root(Local::from_word(word)))
}

/// A form described before any of it is allocated, so that an expander states
/// its whole shape and fails in one place.
pub(super) enum Tree<'ctx> {
    Held(Handle<'ctx>),
    /// A `COMMON-LISP` symbol, or `PACKAGE::NAME`.
    Symbol(&'static str),
    List(Vec<Self>),
}

/// `(operator argument*)`.
pub(super) fn call<'ctx>(operator: &'static str, arguments: Vec<Tree<'ctx>>) -> Tree<'ctx> {
    let mut items = vec![Tree::Symbol(operator)];
    items.extend(arguments);
    Tree::List(items)
}

pub(super) fn build<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    tree: &Tree<'ctx>,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    match tree {
        Tree::Held(handle) => Ok(*handle),
        Tree::Symbol(name) => intern(scope, runtime, name),
        Tree::List(items) => {
            let items = items
                .iter()
                .map(|item| build(scope, runtime, item))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            cons_list(scope, runtime, &items)
        }
    }
}

pub(super) fn fresh_all<'ctx, const N: usize>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> std::result::Result<[Handle<'ctx>; N], ObjectError> {
    let mut symbols = [word_handle(scope, Word::NIL); N];
    for symbol in &mut symbols {
        *symbol = fresh(scope, runtime)?;
    }
    Ok(symbols)
}

struct Clause<'ctx> {
    condition: Handle<'ctx>,
    binding: Option<Handle<'ctx>>,
    body: Vec<Handle<'ctx>>,
}

/// The `:NO-ERROR` clause's lambda list and body.
type NoError<'ctx> = (Handle<'ctx>, Vec<Handle<'ctx>>);

fn parse_clauses<'ctx>(
    scope: &mut Scope<'ctx>,
    values: &[Word],
) -> std::result::Result<(Vec<Clause<'ctx>>, Option<NoError<'ctx>>), ObjectError> {
    let clause_locals: Vec<Local<'_>> = values
        .get(1..)
        .ok_or(ObjectError::TypeError)?
        .iter()
        .copied()
        .map(Local::from_word)
        .collect();
    let clause_handles = scope.root_many(&clause_locals);

    let mut clauses: Vec<Clause<'_>> = Vec::new();
    let mut no_error: Option<(Handle<'_>, Vec<Handle<'_>>)> = None;
    for index in 0..clause_handles.len() {
        let clause_handle = *clause_handles
            .as_slice()
            .get(index)
            .ok_or(ObjectError::TypeError)?;
        let clause_word = scope.get(clause_handle).as_word();
        let parts = scope.list_to_handle_vec(Local::from_word(clause_word))?;
        let parts_slice = parts.as_slice();
        let head = *parts_slice.first().ok_or(ObjectError::TypeError)?;
        let binding_list = *parts_slice.get(1).ok_or(ObjectError::TypeError)?;
        let body: Vec<Handle<'_>> = parts_slice.get(2..).ok_or(ObjectError::TypeError)?.to_vec();
        let head_word = scope.get(head).as_word();
        if symbol_named(scope.context(), head_word, "NO-ERROR") {
            no_error = Some((binding_list, body));
            continue;
        }
        let binding_list_word = scope.get(binding_list).as_word();
        let binding_vars = scope.list_to_handle_vec(Local::from_word(binding_list_word))?;
        let binding = binding_vars.as_slice().first().copied();
        clauses.push(Clause {
            condition: head,
            binding,
            body,
        });
    }
    Ok((clauses, no_error))
}

/// The `HANDLER-BIND` binding of one clause, whose handler saves the condition
/// and goes to `clause_tag`.
fn handler_binding<'ctx>(
    clause: &Clause<'ctx>,
    saved: Handle<'ctx>,
    condition: Handle<'ctx>,
    clause_tag: Handle<'ctx>,
) -> Tree<'ctx> {
    let lambda = call(
        "LAMBDA",
        vec![
            Tree::List(vec![Tree::Held(condition)]),
            call("SETQ", vec![Tree::Held(saved), Tree::Held(condition)]),
            call("GO", vec![Tree::Held(clause_tag)]),
        ],
    );
    Tree::List(vec![
        Tree::Held(clause.condition),
        call("FUNCTION", vec![lambda]),
    ])
}

/// The clause body, spliced into a `LET` so that its declarations stay at the
/// head of a body.
fn clause_body<'ctx>(clause: &Clause<'ctx>, saved: Handle<'ctx>) -> Tree<'ctx> {
    let bindings = clause
        .binding
        .into_iter()
        .map(|variable| Tree::List(vec![Tree::Held(variable), Tree::Held(saved)]))
        .collect();
    let mut items = vec![Tree::List(bindings)];
    items.extend(clause.body.iter().copied().map(Tree::Held));
    call("LET", items)
}

/// Expand `(handler-case protected-form clause*)`.
///
/// A clause is `(type (var) body*)`, `(type () body*)`, or the special
/// `(:no-error (value*) body*)` clause, which runs when `protected-form`
/// returns normally (its values are bound to `(value*)`).
pub(super) fn expand(ctx: &mut ThreadContext, runtime: &Runtime, values: &[Word]) -> Result {
    let mut scope = Scope::new(ctx);
    let protected_word = *values.first().ok_or(ObjectError::TypeError)?;
    let protected = word_handle(&mut scope, protected_word);

    let (clauses, no_error) = parse_clauses(&mut scope, values)?;

    let [block_tag, values_tag, saved] = fresh_all(&mut scope, runtime)?;
    let return_tag = if no_error.is_some() {
        values_tag
    } else {
        block_tag
    };

    let mut bindings = Vec::with_capacity(clauses.len());
    let mut statements = Vec::with_capacity(clauses.len() * 2);
    for clause in &clauses {
        let [clause_tag, condition] = fresh_all(&mut scope, runtime)?;
        bindings.push(handler_binding(clause, saved, condition, clause_tag));
        let body = clause_body(clause, saved);
        statements.push(Tree::Held(clause_tag));
        statements.push(call("RETURN-FROM", vec![Tree::Held(block_tag), body]));
    }
    let protected_return = call(
        "RETURN-FROM",
        vec![Tree::Held(return_tag), Tree::Held(protected)],
    );
    let handler_bind = call("HANDLER-BIND", vec![Tree::List(bindings), protected_return]);
    statements.insert(0, handler_bind);
    let saved_binding = Tree::List(vec![Tree::Held(saved), Tree::List(Vec::new())]);
    let guarded = call(
        "LET",
        vec![Tree::List(vec![saved_binding]), call("TAGBODY", statements)],
    );

    let result = if let Some((lambda_list, body)) = no_error {
        // A clause leaves through `block_tag`, past the `:NO-ERROR` function;
        // only the protected form's values reach it, through `return_tag`.
        let mut items = vec![Tree::Held(lambda_list)];
        items.extend(body.into_iter().map(Tree::Held));
        let leave = call("RETURN-FROM", vec![Tree::Held(block_tag), guarded]);
        let values = call("BLOCK", vec![Tree::Held(return_tag), leave]);
        call("MULTIPLE-VALUE-CALL", vec![call("LAMBDA", items), values])
    } else {
        guarded
    };
    let expansion = call("BLOCK", vec![Tree::Held(block_tag), result]);
    let expansion = build(&mut scope, runtime, &expansion)?;
    Ok(scope.get(expansion).as_word())
}

/// Expand `(ignore-errors form*)` into
/// `(handler-case (progn form*) (error (c) (values nil c)))`.
pub(super) fn expand_ignore_errors(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    let mut scope = Scope::new(ctx);
    let body_locals: Vec<Local<'_>> = values.iter().copied().map(Local::from_word).collect();
    let body = scope.root_many(&body_locals);
    let protected = if body.is_empty() {
        word_handle(&mut scope, Word::NIL)
    } else {
        form(&mut scope, runtime, "PROGN", body.as_slice())?
    };
    let condition_variable = fresh(&mut scope, runtime)?;
    let binding_list = cons_list(&mut scope, runtime, &[condition_variable])?;
    let nil = word_handle(&mut scope, Word::NIL);
    let values_form = form(&mut scope, runtime, "VALUES", &[nil, condition_variable])?;
    let error_symbol = intern(&mut scope, runtime, "ERROR")?;
    let clause = cons_list(
        &mut scope,
        runtime,
        &[error_symbol, binding_list, values_form],
    )?;
    let handler_case_words = [scope.get(protected).as_word(), scope.get(clause).as_word()];
    expand(scope.context_mut(), runtime, &handler_case_words)
}
