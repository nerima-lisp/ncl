//! Restart and cleanup records, and non-local exit.

use ncl_object::{
    FunctionObject, HeapRootedWord, HeapRootedWords, Instance, ObjectError, ObjectRef, Runtime,
    ThreadContext, Word, car, cdr, classify_object, instance_class, make_cons, make_instance,
    make_simple_vector, rplaca, string_length, symbol_function,
};

use crate::class::string_words_equal;
use crate::condition_builtins::is_function;
use crate::error::ConditionError;
use crate::records;

/// A restart record pushed onto the handler cluster.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RestartRecord(Word);

impl RestartRecord {
    /// Return the underlying restart record word.
    #[must_use]
    pub const fn as_word(self) -> Word {
        self.0
    }
    /// Wrap a restart record word (for example one read back off the
    /// dynamic restart stack by `FIND-RESTART`/`COMPUTE-RESTARTS`).
    #[must_use]
    pub const fn from_word(word: Word) -> Self {
        Self(word)
    }
}

const CLASS: &str = "RESTART";

/// Name the class `RESTART` until `ncl-clos` registers its class object.
pub fn register_class(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    if runtime.class(ctx, CLASS).is_none() {
        runtime.define_class(ctx, CLASS, Word::fixnum(1))?;
    }
    Ok(())
}

/// Whether `object` is a restart.
///
/// # Errors
/// Returns an object-layer error when an instance is malformed.
pub fn is_restart(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<bool, ObjectError> {
    if !matches!(classify_object(ctx, object), ObjectRef::Instance(_)) {
        return Ok(false);
    }
    let class = instance_class(ctx, Instance::from_word(object))?;
    Ok(runtime.class(ctx, CLASS) == Some(class))
}

/// `object` itself when it is a restart, and a `TYPE-ERROR` otherwise.
pub fn restart_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    if is_restart(ctx, runtime, object)? {
        Ok(object)
    } else {
        Err(crate::type_error(ctx, runtime, object, CLASS))
    }
}

/// A cleanup record pushed onto the cleanup chain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CleanupRecord(Word);

/// Push a restart with the given name, function, report, and flags.
///
/// # Errors
/// Returns an object-layer error when the record cannot be allocated or the
/// class `RESTART` is not registered.
pub fn push_restart(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    function: Word,
    report: Word,
    interactive: Word,
    test: Word,
) -> Result<RestartRecord, ConditionError> {
    let previous = records::cluster_head(ctx);
    let depth = records::cluster_next_depth(ctx, previous)?;
    let class = runtime.class(ctx, CLASS).ok_or(ObjectError::Layout)?;
    let record: Word = make_instance(
        ctx,
        runtime,
        class,
        &[
            name,
            function,
            report,
            interactive,
            test,
            previous,
            depth,
            Word::NIL,
        ],
    )?
    .into();
    records::set_cluster_head(ctx, record);
    Ok(RestartRecord(record))
}

/// Restore the handler cluster to the head before `record`.
pub fn pop_restart(ctx: &mut ThreadContext, record: RestartRecord) {
    let previous = records::RestartRecord::from_word(record.0)
        .previous(ctx)
        .unwrap_or(Word::NIL);
    records::set_cluster_head(ctx, previous);
}

/// Find the innermost restart named `name`, a symbol or a string.
///
/// # Errors
/// Returns an object-layer error when a record or name is malformed.
pub fn find_restart(ctx: &ThreadContext, name: Word) -> Result<Option<Word>, ConditionError> {
    find_restart_for(ctx, name, Word::NIL)
}

/// Like [`find_restart`], skipping restarts associated only with conditions
/// other than `condition`. A `NIL` condition skips none.
pub fn find_restart_for(
    ctx: &ThreadContext,
    name: Word,
    condition: Word,
) -> Result<Option<Word>, ConditionError> {
    let mut head = records::cluster_head(ctx);
    while head != Word::NIL {
        let record = records::ClusterRecord::from_word(ctx, head).map_err(ConditionError::from)?;
        if let records::ClusterRecord::Restart(restart) = record {
            let restart_name = restart.name(ctx).map_err(ConditionError::from)?;
            if names_match(ctx, restart_name, name)? && applies_to(ctx, head, condition)? {
                return Ok(Some(head));
            }
        }
        head = records::record_previous(ctx, head)?;
    }
    Ok(None)
}

/// Whether `restart` is visible to a search for `condition`.
fn applies_to(ctx: &ThreadContext, restart: Word, condition: Word) -> Result<bool, ConditionError> {
    let mut associated = records::RestartRecord::from_word(restart).conditions(ctx)?;
    if condition == Word::NIL || associated == Word::NIL {
        return Ok(true);
    }
    while associated != Word::NIL {
        if car(ctx, associated)? == condition {
            return Ok(true);
        }
        associated = cdr(ctx, associated)?;
    }
    Ok(false)
}

/// Whether a restart's stored name is the one asked for. Two symbols must be
/// identical. A restart this crate establishes itself is named by a string,
/// which matches any symbol of that name.
fn names_match(ctx: &ThreadContext, stored: Word, wanted: Word) -> Result<bool, ConditionError> {
    if stored == wanted {
        return Ok(true);
    }
    let is_symbol = |word| matches!(classify_object(ctx, word), ObjectRef::Symbol(_));
    let text = |word| {
        if is_symbol(word) {
            ncl_object::symbol_name(ctx, word)
        } else {
            Ok(word)
        }
    };
    if (is_symbol(stored) && is_symbol(wanted)) || stored == Word::NIL || wanted == Word::NIL {
        return Ok(false);
    }
    Ok(string_words_equal(ctx, text(stored)?, text(wanted)?)?)
}

/// Every restart that applies to `condition`, innermost first: associated with
/// it or with no condition, and accepted by its `:TEST` function.
pub fn applicable_restarts(
    ctx: &mut ThreadContext,
    condition: Word,
) -> Result<HeapRootedWords, ConditionError> {
    let condition = HeapRootedWord::new(ctx, condition)?;
    let head = HeapRootedWord::new(ctx, records::cluster_head(ctx))?;
    let mut found = HeapRootedWords::default();
    while head.get() != Word::NIL {
        let record = records::ClusterRecord::from_word(ctx, head.get())?;
        if matches!(record, records::ClusterRecord::Restart(_))
            && applies_to(ctx, head.get(), condition.get())?
            && passes_test(ctx, head.get(), condition.get())?
        {
            found.push(ctx, head.get())?;
        }
        head.set(records::record_previous(ctx, head.get())?);
    }
    Ok(found)
}

fn passes_test(
    ctx: &mut ThreadContext,
    restart: Word,
    condition: Word,
) -> Result<bool, ConditionError> {
    let designator = records::RestartRecord::from_word(restart).test(ctx)?;
    if designator == Word::NIL {
        return Ok(true);
    }
    let function = if matches!(classify_object(ctx, designator), ObjectRef::Symbol(_)) {
        symbol_function(ctx, designator)?
    } else {
        designator
    };
    Ok(ctx.invoke_condition_handler(function, &[condition])? != Word::NIL)
}

/// The innermost applicable restart named `name`.
///
/// # Errors
/// Returns the failures of [`applicable_restarts`].
pub fn applicable_restart(
    ctx: &mut ThreadContext,
    name: Word,
    condition: Word,
) -> Result<Option<Word>, ConditionError> {
    let name = HeapRootedWord::new(ctx, name)?;
    let restarts = applicable_restarts(ctx, condition)?;
    for restart in restarts.iter() {
        let stored = records::RestartRecord::from_word(restart.get()).name(ctx)?;
        if names_match(ctx, stored, name.get())? {
            return Ok(Some(restart.get()));
        }
    }
    Ok(None)
}

/// Collect every active restart into a Lisp list, innermost first.
///
/// # Errors
/// Returns an object-layer error when a record or allocation fails.
pub fn compute_restarts(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Word, ConditionError> {
    compute_restarts_for(ctx, runtime, Word::NIL)
}

/// Like [`compute_restarts`], restricted to [`applicable_restarts`].
pub fn compute_restarts_for(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    condition: Word,
) -> Result<Word, ConditionError> {
    let restarts = applicable_restarts(ctx, condition)?;
    let list = HeapRootedWord::new(ctx, Word::NIL)?;
    for restart in restarts.as_slice().iter().rev() {
        list.set(make_cons(ctx, runtime, restart.get(), list.get())?);
    }
    Ok(list.get())
}

/// Make a function-slot marker that records whether its own restart was
/// invoked. Lisp code cannot build a cons whose cdr is the unbound word.
pub fn make_marker(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ConditionError> {
    // check-added-lines: allow(unbound) tags the marker so no user cons matches it.
    make_cons(ctx, runtime, Word::NIL, Word::UNBOUND).map_err(ConditionError::from)
}

/// Whether the restart carrying `marker` was invoked.
pub fn marker_invoked(ctx: &ThreadContext, marker: Word) -> Result<bool, ConditionError> {
    Ok(car(ctx, marker)? != Word::NIL)
}

/// Invoke a restart with the given arguments.
///
/// When the restart's stored function is a real callable object (as
/// installed by `restart-bind`/`restart-case`), it is called with
/// `arguments` through the generic condition-function invocation hook; its
/// return value (or the transfer performed by a non-local exit inside it) is
/// this call's result, matching `INVOKE-RESTART`.
///
/// Some restarts (for example the `CONTINUE` restart `cerror` installs) use
/// the function slot as an opaque Phase 1 continuation marker rather than a
/// callable object. For those, invocation keeps the original Phase 1
/// contract: the marker word is returned as-is and a pending non-local exit
/// is recorded for the caller to interpret.
///
/// # Errors
/// Returns an object-layer error when `restart` is malformed or the callable
/// function fails.
pub fn invoke_restart(
    ctx: &mut ThreadContext,
    restart: Word,
    arguments: &[Word],
) -> Result<Word, ConditionError> {
    let restart_record = records::RestartRecord::from_word(restart);
    let function = restart_record.function(ctx).map_err(ConditionError::from)?;
    if let Ok(function_object) = FunctionObject::try_from(function) {
        return ctx
            .invoke_condition_handler(function_object.as_word(), arguments)
            .map_err(ConditionError::from);
    }
    // check-added-lines: allow(unbound) recognizes the markers of `make_marker`.
    if cdr(ctx, function).is_ok_and(|tail| tail == Word::UNBOUND) {
        rplaca(ctx, function, Word::TRUE)?;
    }
    ctx.set_non_local_exit(true);
    Ok(function)
}

/// Find a restart by name and invoke it with the given arguments.
///
/// # Errors
/// Returns [`ConditionError::RestartNotFound`] when no restart matches, or the
/// failures of [`find_restart`] and [`invoke_restart`].
pub fn invoke_restart_by_name(
    ctx: &mut ThreadContext,
    name: Word,
    arguments: &[Word],
) -> Result<Word, ConditionError> {
    let restart = find_restart(ctx, name)?.ok_or(ConditionError::RestartNotFound)?;
    invoke_restart(ctx, restart, arguments)
}

/// Read the name of a restart record as a Lisp string, or `NIL` for an
/// anonymous restart.
///
/// # Errors
/// Returns an object-layer error when `restart` is malformed.
pub fn restart_name(ctx: &ThreadContext, restart: Word) -> Result<Word, ConditionError> {
    records::RestartRecord::from_word(restart)
        .name(ctx)
        .map_err(ConditionError::from)
}

/// The function that reports a restart, called with a stream, or `None` when a
/// string or nothing reports it.
///
/// # Errors
/// Returns an object-layer error when `restart` is malformed.
pub fn restart_report_function(
    ctx: &ThreadContext,
    restart: Word,
) -> Result<Option<Word>, ObjectError> {
    let report = records::RestartRecord::from_word(restart).report(ctx)?;
    Ok(is_function(ctx, report).then_some(report))
}

/// Return the format control and arguments of a `CERROR` restart.
///
/// # Errors
/// Returns an object-layer error when `restart` is malformed.
pub fn restart_format_control(
    ctx: &ThreadContext,
    restart: Word,
) -> Result<Option<(Word, Word)>, ObjectError> {
    let restart = records::RestartRecord::from_word(restart);
    let report = restart.report(ctx)?;
    if restart.function(ctx)?.is_unbound() && report.is_cons() {
        Ok(Some((car(ctx, report)?, cdr(ctx, report)?)))
    } else {
        Ok(None)
    }
}

/// The report string of a restart, or its name when no string reports it.
///
/// # Errors
/// Returns an object-layer error when `restart` is malformed.
pub fn restart_text(ctx: &ThreadContext, restart: Word) -> Result<Word, ObjectError> {
    let restart = records::RestartRecord::from_word(restart);
    let report = restart.report(ctx)?;
    if string_length(ctx, report).is_ok() {
        Ok(report)
    } else {
        restart.name(ctx)
    }
}

/// Push a cleanup record whose entry runs during unwind.
///
/// # Errors
/// Returns an object-layer error when the record cannot be allocated.
pub fn push_cleanup(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    entry: Word,
) -> Result<CleanupRecord, ConditionError> {
    let previous = records::cleanup_head(ctx);
    let depth = records::cleanup_next_depth(ctx, previous)?;
    let record = make_simple_vector(ctx, runtime, &[entry, previous, depth])
        .map_err(ConditionError::from)?;
    records::set_cleanup_head(ctx, record);
    Ok(CleanupRecord(record))
}

/// Restore the cleanup chain to the head before `record`.
pub fn pop_cleanup(ctx: &mut ThreadContext, record: CleanupRecord) {
    let previous = records::CleanupRecord::from_word(record.0)
        .previous(ctx)
        .unwrap_or(Word::NIL);
    records::set_cleanup_head(ctx, previous);
}

/// Run the pending non-local exit: clear the cleanup chain and mark the exit.
///
/// Phase 1 pops cleanup records without invoking their entry functions, since
/// those are generated-code addresses. The machine-side transfer to the
/// selected `target_pc` is the L13/L14 unwinder work.
pub fn unwind(ctx: &mut ThreadContext) {
    records::set_cleanup_head(ctx, Word::NIL);
    ctx.set_non_local_exit(true);
}

#[cfg(test)]
#[path = "tests_restart.rs"]
mod tests;
