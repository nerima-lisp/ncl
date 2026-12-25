//! `RESTART-BIND`, `RESTART-CASE`, and `WITH-SIMPLE-RESTART` (C1), expanded
//! onto the dynamic restart stack primitives `NCL-EXT::PUSH-RESTART`/
//! `NCL-EXT::POP-RESTART` exactly as `HANDLER-BIND` expands onto
//! `NCL-EXT::PUSH-HANDLER`/`NCL-EXT::POP-HANDLER`.

use super::association::associate_condition;
use super::define_condition::report_designator;
use super::handler_bind::symbol_named;
use super::handler_case::{cons_list, form, fresh, word_handle};
use ncl_object::{Handle, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// A restart's parsed `:report`/`:interactive`/`:test` options, defaulting
/// to `NIL` (no report string/function, no interactive reader, always
/// applicable).
struct Options<'ctx> {
    report: Handle<'ctx>,
    interactive: Handle<'ctx>,
    test: Handle<'ctx>,
}

/// One parsed `restart-case` clause: `(name (lambda-list) option* body*)`.
struct RestartClause<'ctx> {
    name: Handle<'ctx>,
    lambda_list: Handle<'ctx>,
    options: Options<'ctx>,
    body: Vec<Handle<'ctx>>,
}

fn parse_options<'ctx>(
    scope: &mut Scope<'ctx>,
    items: &[Handle<'ctx>],
) -> (Options<'ctx>, Vec<Handle<'ctx>>) {
    let nil = word_handle(scope, Word::NIL);
    let mut report = nil;
    let mut interactive = nil;
    let mut test = nil;
    let mut index = 0;
    while index + 1 < items.len() {
        let Some(key) = items.get(index).copied() else {
            break;
        };
        let key_word = scope.get(key).as_word();
        let Some(value) = items.get(index + 1).copied() else {
            break;
        };
        if symbol_named(scope.context(), key_word, "REPORT")
            || symbol_named(scope.context(), key_word, "REPORT-FUNCTION")
        {
            report = value;
        } else if symbol_named(scope.context(), key_word, "INTERACTIVE")
            || symbol_named(scope.context(), key_word, "INTERACTIVE-FUNCTION")
        {
            interactive = value;
        } else if symbol_named(scope.context(), key_word, "TEST")
            || symbol_named(scope.context(), key_word, "TEST-FUNCTION")
        {
            test = value;
        } else {
            break;
        }
        index += 2;
    }
    let rest = items.get(index..).unwrap_or(&[]).to_vec();
    (
        Options {
            report,
            interactive,
            test,
        },
        rest,
    )
}

/// Wrap the body in nested restart bindings whose cleanup pops each token.
fn wrap_restarts<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    restarts: &[(Handle<'ctx>, Handle<'ctx>, Options<'ctx>, Handle<'ctx>)],
    body: Handle<'ctx>,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    // The first restart wraps the body first, so it is pushed last and found
    // first.
    let mut result = body;
    for (name, function, options, token) in restarts {
        let name_form = form(scope, runtime, "QUOTE", &[*name])?;
        let push = form(
            scope,
            runtime,
            "NCL-EXT::PUSH-RESTART",
            &[
                name_form,
                *function,
                options.report,
                options.interactive,
                options.test,
            ],
        )?;
        let binding_pair = cons_list(scope, runtime, &[*token, push])?;
        let binding_list = cons_list(scope, runtime, &[binding_pair])?;
        let pop = form(scope, runtime, "NCL-EXT::POP-RESTART", &[*token])?;
        let body_form = form(scope, runtime, "UNWIND-PROTECT", &[result, pop])?;
        result = form(scope, runtime, "LET", &[binding_list, body_form])?;
    }
    Ok(result)
}

/// Expand `(restart-bind ((name function-form option*)*) body*)`.
pub(super) fn expand_restart_bind(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    let mut scope = Scope::new(ctx);
    let clause_list_word = *values.first().ok_or(ObjectError::TypeError)?;
    let clause_locals = scope.list_to_handle_vec(Local::from_word(clause_list_word))?;
    let body_locals: Vec<Local<'_>> = values
        .get(1..)
        .ok_or(ObjectError::TypeError)?
        .iter()
        .copied()
        .map(Local::from_word)
        .collect();
    let body_handles = scope.root_many(&body_locals);
    let body = if body_handles.is_empty() {
        word_handle(&mut scope, Word::NIL)
    } else {
        form(&mut scope, runtime, "PROGN", body_handles.as_slice())?
    };

    let mut restarts = Vec::with_capacity(clause_locals.len());
    for index in 0..clause_locals.len() {
        let clause_handle = *clause_locals
            .as_slice()
            .get(index)
            .ok_or(ObjectError::TypeError)?;
        let clause_word = scope.get(clause_handle).as_word();
        let parts = scope.list_to_handle_vec(Local::from_word(clause_word))?;
        let parts_slice = parts.as_slice();
        let name = *parts_slice.first().ok_or(ObjectError::TypeError)?;
        let function = *parts_slice.get(1).ok_or(ObjectError::TypeError)?;
        let rest = parts_slice.get(2..).unwrap_or(&[]).to_vec();
        let (options, _unused) = parse_options(&mut scope, &rest);
        let token = fresh(&mut scope, runtime)?;
        restarts.push((name, function, options, token));
    }
    let expanded = wrap_restarts(&mut scope, runtime, &restarts, body)?;
    Ok(scope.get(expanded).as_word())
}

/// Expand `(restart-case protected-form clause*)`.
///
/// A clause is `(name (lambda-list) option* body*)`. Each clause's restart
/// function only saves the arguments `INVOKE-RESTART` supplies and transfers
/// control to the clause's tag, so the body runs in the dynamic environment of
/// the `RESTART-CASE` form, not in that of the invoker. `environment` is the one
/// `protected-form` is expanded in.
pub(super) fn expand_restart_case(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
    environment: Word,
) -> Result {
    let mut scope = Scope::new(ctx);
    let environment = word_handle(&mut scope, environment);
    let protected = word_handle(&mut scope, *values.first().ok_or(ObjectError::TypeError)?);
    let clause_locals: Vec<Local<'_>> = values
        .get(1..)
        .ok_or(ObjectError::TypeError)?
        .iter()
        .copied()
        .map(Local::from_word)
        .collect();
    let clause_handles = scope.root_many(&clause_locals);

    let mut clauses = Vec::with_capacity(clause_handles.len());
    for index in 0..clause_handles.len() {
        let clause_handle = *clause_handles
            .as_slice()
            .get(index)
            .ok_or(ObjectError::TypeError)?;
        let clause_word = scope.get(clause_handle).as_word();
        let parts = scope.list_to_handle_vec(Local::from_word(clause_word))?;
        let parts_slice = parts.as_slice();
        let name = *parts_slice.first().ok_or(ObjectError::TypeError)?;
        let lambda_list = *parts_slice.get(1).ok_or(ObjectError::TypeError)?;
        let rest = parts_slice.get(2..).unwrap_or(&[]).to_vec();
        let (options, body) = parse_options(&mut scope, &rest);
        clauses.push(RestartClause {
            name,
            lambda_list,
            options,
            body,
        });
    }

    let block_tag = fresh(&mut scope, runtime)?;
    let saved_arguments = fresh(&mut scope, runtime)?;
    let mut restarts = Vec::with_capacity(clauses.len());
    let mut clause_statements = Vec::with_capacity(clauses.len() * 2);
    for clause in &clauses {
        let args_variable = fresh(&mut scope, runtime)?;
        let clause_tag = fresh(&mut scope, runtime)?;
        // The clause body is spliced into the `LAMBDA` so that its declarations
        // stay at the head of a body.
        let mut lambda_items = vec![clause.lambda_list];
        lambda_items.extend_from_slice(&clause.body);
        let inner_lambda = form(&mut scope, runtime, "LAMBDA", &lambda_items)?;
        let applied = form(
            &mut scope,
            runtime,
            "APPLY",
            &[inner_lambda, saved_arguments],
        )?;
        let returned = form(&mut scope, runtime, "RETURN-FROM", &[block_tag, applied])?;
        clause_statements.extend([clause_tag, returned]);
        let save = form(
            &mut scope,
            runtime,
            "SETQ",
            &[saved_arguments, args_variable],
        )?;
        let transfer = form(&mut scope, runtime, "GO", &[clause_tag])?;
        let rest_marker = intern_rest_marker(&mut scope, runtime)?;
        let outer_lambda_list = cons_list(&mut scope, runtime, &[rest_marker, args_variable])?;
        let function = form(
            &mut scope,
            runtime,
            "LAMBDA",
            &[outer_lambda_list, save, transfer],
        )?;
        let options = function_options(&mut scope, runtime, &clause.options)?;
        let token = fresh(&mut scope, runtime)?;
        restarts.push((clause.name, function, options, token));
    }

    let tokens: Vec<_> = restarts.iter().map(|restart| restart.3).collect();
    let protected = associate_condition(&mut scope, runtime, protected, environment, &tokens)?;
    let protected_return = form(&mut scope, runtime, "RETURN-FROM", &[block_tag, protected])?;
    let wrapped = wrap_restarts(&mut scope, runtime, &restarts, protected_return)?;
    let mut statements = vec![wrapped];
    statements.append(&mut clause_statements);
    let tagbody = form(&mut scope, runtime, "TAGBODY", &statements)?;
    let nil = word_handle(&mut scope, Word::NIL);
    let binding = cons_list(&mut scope, runtime, &[saved_arguments, nil])?;
    let binding_list = cons_list(&mut scope, runtime, &[binding])?;
    let body = form(&mut scope, runtime, "LET", &[binding_list, tagbody])?;
    let block_form = form(&mut scope, runtime, "BLOCK", &[block_tag, body])?;
    Ok(scope.get(block_form).as_word())
}

/// The clause options with `:REPORT`, `:INTERACTIVE` and `:TEST` function
/// names and lambda expressions turned into functions.
fn function_options<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    options: &Options<'ctx>,
) -> std::result::Result<Options<'ctx>, ObjectError> {
    let mut function = |value: Handle<'ctx>| {
        let word = scope.get(value).as_word();
        let is_function_form = word.is_cons()
            && symbol_named(
                scope.context(),
                ncl_object::car(scope.context(), word)?,
                "FUNCTION",
            );
        if word == Word::NIL || is_function_form {
            Ok(value)
        } else {
            report_designator(scope, runtime, value)
        }
    };
    Ok(Options {
        report: function(options.report)?,
        interactive: function(options.interactive)?,
        test: function(options.test)?,
    })
}

fn intern_rest_marker<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    scope.intern(runtime, "COMMON-LISP", "&REST")
}

pub(super) fn intern_keyword<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: &str,
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    scope.intern(runtime, "KEYWORD", name)
}
