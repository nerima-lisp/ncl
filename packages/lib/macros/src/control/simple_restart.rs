//! `WITH-SIMPLE-RESTART`, expanded onto `RESTART-CASE`.

use super::handler_case::{Tree, build, call, cons_list, form, fresh, word_handle};
use super::restart_case::{expand_restart_case, intern_keyword};
use ncl_object::{Handle, Local, ObjectError, Runtime, Scope, ThreadContext, Word};

type Result<T = Word> = std::result::Result<T, ObjectError>;

/// Expand `(with-simple-restart (name report) body*)` into
/// `(restart-case (progn body*) (name () report))`, i.e. a restart with no
/// arguments whose invocation simply returns from the protected form.
pub(super) fn expand_with_simple_restart(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &[Word],
) -> Result {
    let mut scope = Scope::new(ctx);
    let heading_word = *values.first().ok_or(ObjectError::TypeError)?;
    let heading = scope.list_to_handle_vec(Local::from_word(heading_word))?;
    let heading_slice = heading.as_slice();
    let name = *heading_slice.first().ok_or(ObjectError::TypeError)?;

    let body_locals: Vec<Local<'_>> = values
        .get(1..)
        .ok_or(ObjectError::TypeError)?
        .iter()
        .copied()
        .map(Local::from_word)
        .collect();
    let body_handles = scope.root_many(&body_locals);
    let protected = if body_handles.is_empty() {
        word_handle(&mut scope, Word::NIL)
    } else {
        form(&mut scope, runtime, "PROGN", body_handles.as_slice())?
    };

    let empty_lambda_list = word_handle(&mut scope, Word::NIL);
    let nil_body = build(
        &mut scope,
        runtime,
        &call("VALUES", vec![Tree::List(Vec::new()), Tree::Symbol("T")]),
    )?;
    let mut clause_items = vec![name, empty_lambda_list];
    if let Some((format_control, format_arguments)) =
        heading_slice.get(1..).and_then(<[_]>::split_first)
    {
        let report = report_function(&mut scope, runtime, *format_control, format_arguments)?;
        let report_keyword = intern_keyword(&mut scope, runtime, "REPORT")?;
        clause_items.push(report_keyword);
        clause_items.push(report);
    }
    clause_items.push(nil_body);
    let clause = cons_list(&mut scope, runtime, &clause_items)?;

    let restart_case_words = [scope.get(protected).as_word(), scope.get(clause).as_word()];
    expand_restart_case(scope.context_mut(), runtime, &restart_case_words, Word::NIL)
}

/// The `:REPORT` of `WITH-SIMPLE-RESTART`: its string without arguments, and
/// otherwise a function that formats the control with them when the restart is
/// reported.
fn report_function<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    format_control: Handle<'ctx>,
    format_arguments: &[Handle<'ctx>],
) -> std::result::Result<Handle<'ctx>, ObjectError> {
    let control_word = scope.get(format_control).as_word();
    if format_arguments.is_empty()
        && ncl_object::string_length(scope.context(), control_word).is_ok()
    {
        return Ok(format_control);
    }
    let stream = fresh(scope, runtime)?;
    let mut operands = vec![Tree::Held(stream), Tree::Held(format_control)];
    operands.extend(format_arguments.iter().copied().map(Tree::Held));
    let lambda = call(
        "LAMBDA",
        vec![
            Tree::List(vec![Tree::Held(stream)]),
            call("FORMAT", operands),
        ],
    );
    build(scope, runtime, &lambda)
}
