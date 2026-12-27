//! Signalling and handler records.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, make_simple_vector, make_string};

use crate::class::{class_named, condition_class_of, direct_parents, superclass_of};
use crate::error::ConditionError;
use crate::records;

/// A token capturing the handler-cluster head before a handler push.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HandlerChain(Word);

impl HandlerChain {
    /// Return the handler-cluster head captured before the push.
    #[must_use]
    pub const fn as_word(self) -> Word {
        self.0
    }

    /// Recreate a chain token from a previously captured head.
    #[must_use]
    pub const fn from_word(word: Word) -> Self {
        Self(word)
    }
}

/// Push a handler for `class` onto the handler cluster.
///
/// The handler is active until [`pop_handler`] restores the captured head.
///
/// # Errors
/// Returns an object-layer error when the record cannot be allocated.
pub fn push_handler(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: crate::class::ConditionClass,
    handler: Word,
) -> Result<HandlerChain, ConditionError> {
    push_handler_group(ctx, runtime, &[(class, handler)])
}

/// Push several handlers as one group, with the first handler searched first.
///
/// Every record in the group has the same dynamic depth. While a handler from
/// that group runs, `signal_matched` disables that depth so the group is not
/// visible to signals raised by its own handler body.
///
/// # Errors
/// Returns an object-layer error when the records cannot be allocated.
pub fn push_handler_group(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    handlers: &[(crate::class::ConditionClass, Word)],
) -> Result<HandlerChain, ConditionError> {
    let added_root = ctx.root_condition_handler_head();
    let previous =
        HeapRootedWord::new(ctx, records::cluster_head(ctx)).map_err(ConditionError::from)?;
    let result = (|| -> Result<(), ConditionError> {
        let mut rooted = Vec::with_capacity(handlers.len());
        for &(class, handler) in handlers {
            rooted.push((
                HeapRootedWord::new(ctx, class.as_word()).map_err(ConditionError::from)?,
                HeapRootedWord::new(ctx, handler).map_err(ConditionError::from)?,
            ));
        }
        let depth = records::cluster_next_depth(ctx, previous.get())?;
        for (class, handler) in rooted.iter().rev() {
            let previous_head = records::cluster_head(ctx);
            let record = make_simple_vector(
                ctx,
                runtime,
                &[
                    records::HANDLER_TAG,
                    class.get(),
                    handler.get(),
                    previous_head,
                    depth,
                ],
            )
            .map_err(ConditionError::from)?;
            records::set_cluster_head(ctx, record);
        }
        Ok(())
    })();
    if let Err(error) = result {
        records::set_cluster_head(ctx, previous.get());
        if added_root {
            let _ = ctx.unroot_condition_handler_head(runtime);
        }
        return Err(error);
    }
    Ok(HandlerChain(previous.get()))
}

/// Restore the handler cluster to the head captured by `chain`.
pub fn pop_handler(ctx: &mut ThreadContext, runtime: &Runtime, chain: HandlerChain) {
    records::set_cluster_head(ctx, chain.0);
    if chain.0 == Word::NIL {
        let _ = ctx.unroot_condition_handler_head(runtime);
    }
}

/// Signal a condition, offering it to every applicable handler.
///
/// Matching handlers run innermost first until one transfers control. An
/// unhandled warning is muffled and returns `Ok`; any other unhandled
/// condition returns [`ConditionError::Unhandled`].
///
/// # Errors
/// Returns an object-layer error when the condition or a record is malformed,
/// or [`ConditionError::Unhandled`] when no handler transferred control and
/// the condition is not a warning.
pub fn signal(ctx: &mut ThreadContext, condition: Word) -> Result<(), ConditionError> {
    // Classify before running handlers: a collection inside one may move
    // `condition`.
    let class = condition_class_of(ctx, condition)?;
    let is_warning = class_named(ctx, class.as_word(), "WARNING")?;
    if signal_matched(ctx, condition)? || is_warning {
        return Ok(());
    }
    Err(ConditionError::Unhandled)
}

/// Signal a condition, reporting whether a handler transferred control.
///
/// A handler that returns normally declines, and the search continues with the
/// next applicable handler. Unlike [`signal`], this never muffles an unhandled
/// warning on its own: `Ok(false)` means every applicable handler declined,
/// regardless of the condition's class. `WARN`'s caller uses this to decide
/// whether the default report should print.
///
/// # Errors
/// Returns an object-layer error when the condition or a record is
/// malformed, or the failure of an invoked handler.
pub fn signal_matched(ctx: &mut ThreadContext, condition: Word) -> Result<bool, ConditionError> {
    if ctx.handlers_are_spent() {
        return Ok(false);
    }
    let class = condition_class_of(ctx, condition)?.as_word();
    let class = HeapRootedWord::new(ctx, class)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let record = HeapRootedWord::new(ctx, records::cluster_head(ctx))?;
    while record.get() != Word::NIL {
        let cluster = records::ClusterRecord::from_word(ctx, record.get())?;
        if let records::ClusterRecord::Handler(handler) = cluster {
            let depth = handler.depth(ctx)?;
            let handler_class = handler.class(ctx)?;
            if !ctx.condition_handler_depth_disabled(depth)
                && handles(ctx, depth, class.get(), condition.get(), handler_class)?
            {
                // A type test may have moved the record.
                let handler = records::HandlerRecord::from_word(record.get());
                let function = handler.function(ctx)?;
                if transfers_control(ctx, depth, function, condition.get())? {
                    return Ok(true);
                }
            }
        }
        record.set(records::record_previous(ctx, record.get())?);
    }
    Ok(false)
}

/// Run `body` with the handler group at `depth`, and every newer one, hidden
/// from the signals it raises.
fn with_group_hidden<T>(
    ctx: &mut ThreadContext,
    depth: i64,
    body: impl FnOnce(&mut ThreadContext) -> T,
) -> Result<T, ConditionError> {
    let head = HeapRootedWord::new(ctx, records::cluster_head(ctx))?;
    let head_depth = records::cluster_record_depth(ctx, head.get())?;
    ctx.disable_condition_handler_depth(depth, head_depth);
    let result = body(ctx);
    ctx.restore_condition_handler_depth();
    records::set_cluster_head(ctx, head.get());
    Ok(result)
}

/// Run one handler and report whether it left a non-local exit pending instead
/// of declining.
fn transfers_control(
    ctx: &mut ThreadContext,
    depth: i64,
    function: Word,
    condition: Word,
) -> Result<bool, ConditionError> {
    let result = with_group_hidden(ctx, depth, |ctx| {
        ncl_object::with_roots(ctx, &[function, condition], |ctx, roots| {
            let function = **roots.first().ok_or(ncl_object::ObjectError::Layout)?;
            let condition = **roots.get(1).ok_or(ncl_object::ObjectError::Layout)?;
            ctx.invoke_condition_handler(function, &[condition])
        })
    })?;
    match result {
        // A builtin restart invoked as a handler returns with the exit pending.
        Ok(_) => Ok(ctx.is_unwinding()),
        Err(ncl_object::ObjectError::NonLocalExit) => Ok(true),
        Err(error) => Err(ConditionError::from(error)),
    }
}

/// Signal an error condition, raising a non-local exit when unhandled.
///
/// # Errors
/// Returns [`ConditionError::Unhandled`] after recording a pending exit.
pub fn error(ctx: &mut ThreadContext, condition: Word) -> Result<(), ConditionError> {
    match signal(ctx, condition) {
        Ok(()) => Ok(()),
        Err(ConditionError::Unhandled) => Err(record_unhandled(ctx)),
        Err(error) => Err(error),
    }
}

/// Leave the non-local exit that stops execution after an unhandled condition.
pub fn record_unhandled(ctx: &mut ThreadContext) -> ConditionError {
    // check-added-lines: allow(unsupported) unhandled condition propagation
    ctx.set_pending(ncl_object::ObjectError::Unsupported);
    ctx.set_non_local_exit(true);
    ConditionError::Unhandled
}

/// Signal a warning condition; an unhandled warning is muffled.
///
/// # Errors
/// Returns an object-layer error when the condition is malformed.
pub fn warn(ctx: &mut ThreadContext, condition: Word) -> Result<(), ConditionError> {
    match signal(ctx, condition) {
        Ok(()) | Err(ConditionError::Unhandled) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Signal a condition with a `MUFFLE-WARNING` restart active, reporting
/// whether a handler muffled it or transferred control elsewhere.
///
/// Muffling ends here; any other transfer is left pending for the caller.
///
/// # Errors
/// Returns the failures of [`signal_matched`] and of allocating the restart.
pub fn signal_muffleable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    condition: Word,
) -> Result<bool, ConditionError> {
    let condition = HeapRootedWord::new(ctx, condition)?;
    let marker = crate::restart::make_marker(ctx, runtime)?;
    let marker = HeapRootedWord::new(ctx, marker)?;
    let name = make_string(ctx, runtime, &"MUFFLE-WARNING".chars().collect::<Vec<_>>())?;
    let restart = crate::restart::push_restart(
        ctx,
        runtime,
        name,
        marker.get(),
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let restart = HeapRootedWord::new(ctx, restart.as_word())?;
    let depth = ctx.dynamic_frame_depth();
    let matched = signal_matched(ctx, condition.get());
    let restart = crate::restart::RestartRecord::from_word(restart.get());
    crate::restart::pop_restart(ctx, restart);
    if crate::restart::marker_invoked(ctx, marker.get())? {
        ctx.finish_non_local_exit(depth);
    }
    matched
}

/// Signal a condition after installing a `CONTINUE` restart.
///
/// The restart uses a non-callable continuation marker, and `continue_args`
/// supplies its report. The restart is removed before returning.
///
/// # Errors
/// Returns [`ConditionError::Unhandled`] after recording a pending exit when no
/// handler transferred control, and otherwise the same failures as [`signal`].
pub fn cerror(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    continue_args: Word,
    condition: Word,
) -> Result<(), ConditionError> {
    if signal_continuable(ctx, runtime, continue_args, condition)? {
        Ok(())
    } else {
        Err(record_unhandled(ctx))
    }
}

/// Signal a condition with [`cerror`]'s `CONTINUE` restart active, reporting
/// whether a handler continued or transferred control elsewhere.
///
/// # Errors
/// Returns the failures of [`signal_matched`] and of allocating the restart.
pub fn signal_continuable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    continue_args: Word,
    condition: Word,
) -> Result<bool, ConditionError> {
    ncl_object::with_roots(ctx, &[continue_args, condition], |ctx, roots| {
        let continue_args = roots.first().ok_or(ncl_object::ObjectError::Layout)?;
        let condition = roots.get(1).ok_or(ncl_object::ObjectError::Layout)?;
        let name = make_string(ctx, runtime, &"CONTINUE".chars().collect::<Vec<_>>())?;
        let restart = crate::restart::push_restart(
            ctx,
            runtime,
            name,
            // check-added-lines: allow(unbound) CERROR needs a non-callable resume marker.
            Word::UNBOUND,
            continue_args.get(),
            Word::NIL,
            Word::NIL,
        )
        .map_err(condition_object_error)?;
        ncl_object::with_root(ctx, &mut restart.as_word(), |ctx, restart| {
            // `signal_matched`, not `signal`: the caller (`CERROR`'s builtin)
            // needs to distinguish "a handler ran" from "unhandled" to know
            // whether to print the default report, and `ConditionError`
            // does not survive this closure's `ObjectError` boundary.
            let depth = ctx.dynamic_frame_depth();
            let result = signal_matched(ctx, condition.get());
            let continued = ctx.is_unwinding()
                && ctx
                    .values()
                    .first()
                    // check-added-lines: allow(unbound) distinguish CERROR's resume from other exits.
                    .is_some_and(|value| *value == Word::UNBOUND);
            if continued {
                ctx.finish_non_local_exit(depth);
            } else {
                ctx.discard_suspended_exits(depth);
            }
            let restart = crate::restart::RestartRecord::from_word(restart.get());
            crate::restart::pop_restart(ctx, restart);
            result.map_err(condition_object_error)
        })
    })
    .map_err(ConditionError::from)
}

const fn condition_object_error(error: ConditionError) -> ncl_object::ObjectError {
    match error {
        ConditionError::Object(error) => error,
        ConditionError::Unhandled
        | ConditionError::NotACondition
        | ConditionError::RestartNotFound
        | ConditionError::ChainCorrupt => ncl_object::ObjectError::Layout,
    }
}

/// Whether a handler record's `handler_class` applies to `condition`, whose
/// class is `class`. A cons is `(typep . specifier)` for a type specifier that
/// names no condition class; its test runs as hidden as the handler at `depth`.
fn handles(
    ctx: &mut ThreadContext,
    depth: i64,
    class: Word,
    condition: Word,
    handler_class: Word,
) -> Result<bool, ConditionError> {
    if !handler_class.is_cons() {
        return class_matches(ctx, class, handler_class);
    }
    let typep = ncl_object::car(ctx, handler_class)?;
    let specifier = ncl_object::cdr(ctx, handler_class)?;
    let typep = HeapRootedWord::new(ctx, typep)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let specifier = HeapRootedWord::new(ctx, specifier)?;
    Ok(with_group_hidden(ctx, depth, |ctx| {
        satisfies_specifier(ctx, &typep, &condition, specifier.get())
    })??)
}

/// `TYPEP`, except that `SATISFIES` calls its predicate here, also inside
/// `AND`, `OR` and `NOT`.
fn satisfies_specifier(
    ctx: &mut ThreadContext,
    typep: &HeapRootedWord,
    condition: &HeapRootedWord,
    specifier: Word,
) -> Result<bool, ncl_object::ObjectError> {
    let specifier = HeapRootedWord::new(ctx, specifier)?;
    let operator = if specifier.get().is_cons() {
        let head = ncl_object::car(ctx, specifier.get())?;
        crate::register::symbol_text(ctx, head).unwrap_or_default()
    } else {
        String::new()
    };
    if !matches!(operator.as_str(), "AND" | "OR" | "NOT" | "SATISFIES") {
        let arguments = [condition.get(), specifier.get()];
        let result = ctx.invoke_condition_handler(typep.get(), &arguments)?;
        return Ok(result != Word::NIL);
    }
    let rest = HeapRootedWord::new(ctx, ncl_object::cdr(ctx, specifier.get())?)?;
    if operator == "SATISFIES" {
        let predicate = ncl_object::car(ctx, rest.get())?;
        let result = ctx.invoke_condition_handler(predicate, &[condition.get()])?;
        return Ok(result != Word::NIL);
    }
    let conjunction = operator == "AND";
    while rest.get() != Word::NIL {
        let operand = ncl_object::car(ctx, rest.get())?;
        let matched = satisfies_specifier(ctx, typep, condition, operand)?;
        if operator == "NOT" {
            return Ok(!matched);
        }
        if matched != conjunction {
            return Ok(matched);
        }
        rest.set(ncl_object::cdr(ctx, rest.get())?);
    }
    Ok(conjunction)
}

/// Whether `handler_class` equals `class` or one of its ancestors, walking
/// every direct superclass when a class has more than one (the full
/// precedence list, matching `TYPEP`).
fn class_matches(
    ctx: &ThreadContext,
    class: Word,
    handler_class: Word,
) -> Result<bool, ConditionError> {
    if class == handler_class {
        return Ok(true);
    }
    for parent in direct_parents(ctx, superclass_of(ctx, class)?)? {
        if class_matches(ctx, parent, handler_class)? {
            return Ok(true);
        }
    }
    Ok(false)
}
