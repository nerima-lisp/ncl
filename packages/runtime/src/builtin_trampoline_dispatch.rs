use super::{
    FunctionObject, NativeCallResult, NativeInvocation, ObjectRuntime, ThreadContext, Word,
    error_result, unregister_heap_roots,
};
use ncl_object::MultipleValues;
use ncl_sys::Thread;
use std::ptr::NonNull;

/// Record an error at the native boundary without retaining a transient exit.
pub fn record_boundary_error(context: &mut ThreadContext, error: ncl_object::ObjectError) {
    match error {
        ncl_object::ObjectError::NonLocalExit if context.is_unwinding() => {}
        ncl_object::ObjectError::NonLocalExit => {
            eprintln!(
                "ncl-diag: exit without unwinding\n{}",
                std::backtrace::Backtrace::force_capture()
            );
            context.set_pending(ncl_object::ObjectError::ControlError);
        }
        other => context.set_pending(other),
    }
}

/// Registers available to the generic trampoline stub, in the order the
/// shared `extern "C"` dispatcher receives them. `argc`/`a0..a3`/`rest` mirror
/// the native Lisp calling convention's own argument-count/argument-list
/// registers; `function_object`/`thread_ptr` are the two pinned registers the
/// ISA stub moves into ordinary argument slots before tail-calling this
/// function.
pub(super) extern "C" fn dispatch(
    argc: u64,
    a0: u64,
    a1: u64,
    a2: u64,
    a3: u64,
    rest: u64,
    function_object: u64,
    thread_ptr: u64,
) -> NativeCallResult {
    let Ok(address) = usize::try_from(thread_ptr) else {
        return error_result();
    };
    let Some(thread) = NonNull::new(std::ptr::without_provenance_mut::<Thread>(address)) else {
        return error_result();
    };
    // `unwrap_or_else` is banned project-wide by `check_added_lines.py`
    // (its one exemption is the `PoisonError::into_inner` idiom), so this
    // stays a `match` rather than the `Option::map_or_else`/`unwrap_or_else`
    // form clippy would otherwise prefer.
    #[expect(
        clippy::option_if_let_else,
        reason = "The match avoids the unwrap_or_else form rejected by the added-lines gate."
    )]
    match ncl_sys::with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        dispatch_with_context(invocation, argc, [a0, a1, a2, a3], rest, function_object)
    }) {
        Some(result) => result,
        None => error_result(),
    }
}

pub(super) fn dispatch_with_context(
    invocation: &mut NativeInvocation<'_>,
    argc: u64,
    registers: [u64; 4],
    rest: u64,
    function_object: u64,
) -> NativeCallResult {
    let context: &mut ThreadContext = invocation.context;
    let object: &ObjectRuntime = invocation.object;
    let Some(count) = Word::from_bits(argc)
        .as_fixnum()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|count| *count <= ncl_sys::CALL_ARGUMENTS_LIMIT)
    else {
        context.set_pending(ncl_object::ObjectError::Layout);
        return error_result();
    };
    let Ok(function) = FunctionObject::try_from(Word::from_bits(function_object)) else {
        context.set_pending(ncl_object::ObjectError::Unbound);
        return error_result();
    };
    let mut values = MultipleValues::new();
    let result = if count <= registers.len() {
        let mut arguments = [Word::NIL; 4];
        for (target, source) in arguments.iter_mut().zip(registers).take(count) {
            *target = Word::from_bits(source);
        }
        let mut root_tokens = [None; 4];
        let (arguments, _) = arguments.split_at_mut(count);
        let (root_tokens, _) = root_tokens.split_at_mut(count);
        call_with_heap_rooted_arguments(
            context,
            object,
            function.as_word(),
            arguments,
            root_tokens,
            &mut values,
        )
    } else {
        let Ok(mut arguments) = copy_extended_arguments(registers, rest, count) else {
            context.set_pending(ncl_object::ObjectError::Layout);
            return error_result();
        };
        let mut root_tokens = vec![None; count];
        call_with_heap_rooted_arguments(
            context,
            object,
            function.as_word(),
            &mut arguments,
            &mut root_tokens,
            &mut values,
        )
    };
    match result {
        Ok(value) => publish_result(context, value, &values),
        Err(error) => signal_builtin_error(context, object, error),
    }
}

pub(super) fn signal_builtin_error(
    context: &mut ThreadContext,
    object: &ObjectRuntime,
    error: ncl_object::ObjectError,
) -> NativeCallResult {
    match error {
        ncl_object::ObjectError::NonLocalExit => {
            record_boundary_error(context, ncl_object::ObjectError::NonLocalExit);
            error_result()
        }
        error => {
            if let Some(condition) = context.take_pending_condition() {
                return signal_condition_error(context, condition, error);
            }
            if matches!(
                error,
                ncl_object::ObjectError::Storage(ncl_sys::StorageCondition::CapacityExceeded)
            ) && let Some(condition) = crate::signal::reserved_storage_condition(context)
            {
                return signal_condition_error(context, condition, error);
            }
            if let Some(converter) = object.lisp_error_converter() {
                match converter(context, object, ncl_object::LispError::Object(error)) {
                    Ok(condition) => return signal_condition_error(context, condition, error),
                    Err(conversion_error) => {
                        if matches!(
                            conversion_error,
                            ncl_object::ObjectError::Storage(
                                ncl_sys::StorageCondition::CapacityExceeded
                            )
                        ) && let Some(condition) =
                            crate::signal::reserved_storage_condition(context)
                        {
                            return signal_condition_error(context, condition, conversion_error);
                        }
                        record_boundary_error(context, conversion_error);
                        return error_result();
                    }
                }
            }
            record_boundary_error(context, error);
            error_result()
        }
    }
}

pub(super) fn signal_condition_error(
    context: &mut ThreadContext,
    condition: Word,
    original_error: ncl_object::ObjectError,
) -> NativeCallResult {
    match ncl_conditions::error(context, condition) {
        Ok(()) => {
            let values = context.values().to_vec();
            let value = values.first().copied().unwrap_or(Word::NIL);
            publish_values(context, value, &values)
        }
        Err(ncl_conditions::ConditionError::Unhandled) => {
            context.set_pending_condition(condition);
            record_boundary_error(context, ncl_object::ObjectError::TypeError);
            error_result()
        }
        Err(condition_error) => {
            let error = match condition_error {
                ncl_conditions::ConditionError::Object(error) => error,
                // check-added-lines: allow(wildcard) preserve the original error.
                _ => original_error,
            };
            record_boundary_error(context, error);
            error_result()
        }
    }
}

fn copy_extended_arguments(
    registers: [u64; 4],
    rest: u64,
    count: usize,
) -> Result<Vec<Word>, ncl_object::ObjectError> {
    let rest_count = count.saturating_sub(registers.len());
    let rest_words = ncl_sys::copy_native_words(rest, rest_count)
        .map_err(|_| ncl_object::ObjectError::Layout)?;
    let mut arguments = Vec::with_capacity(count);
    arguments.extend(registers.into_iter().map(Word::from_bits));
    arguments.extend(rest_words);
    Ok(arguments)
}

fn call_with_heap_rooted_arguments(
    context: &mut ThreadContext,
    object: &ObjectRuntime,
    function: Word,
    arguments: &mut [Word],
    root_tokens: &mut [Option<ncl_sys::RootToken>],
    values: &mut MultipleValues,
) -> Result<Word, ncl_object::ObjectError> {
    if arguments.len() != root_tokens.len() {
        return Err(ncl_object::ObjectError::Layout);
    }
    let mut rooted_function = function;
    let function_token = ncl_object::push_heap_root(object, &mut rooted_function);
    for (argument, token) in arguments.iter_mut().zip(root_tokens.iter_mut()) {
        *token = Some(ncl_object::push_heap_root(object, argument));
    }
    let result = FunctionObject::try_from(rooted_function).and_then(|function| {
        object
            .call_builtin_if_registered(context, function, arguments, values)
            .ok_or(ncl_object::ObjectError::Unbound)?
    });
    if let Err(
        error @ (ncl_object::ObjectError::TypeError | ncl_object::ObjectError::ControlError),
    ) = result
    {
        eprintln!("ncl-diag: error {error:?}");
        diag_builtin(context, rooted_function, arguments);
    }
    let arguments_popped = unregister_heap_roots(
        object,
        root_tokens.iter_mut().rev().filter_map(Option::take),
    );
    let function_popped = ncl_object::unregister_heap_root(object, function_token);
    if arguments_popped.is_err() || function_popped.is_err() {
        return Err(ncl_object::ObjectError::RootStackCorrupted);
    }
    result
}

fn diag_builtin(context: &mut ThreadContext, function: Word, arguments: &[Word]) {
    let name = ncl_object::function_name(context, ncl_object::Function::from_word(function))
        .map_or(Word::NIL, |name| name);
    eprintln!("ncl-diag: builtin {}", diag_word(context, name));
    for argument in arguments {
        eprintln!("ncl-diag:   argument {}", diag_word(context, *argument));
    }
}

fn diag_word(context: &mut ThreadContext, word: Word) -> String {
    if word == Word::NIL {
        return "NIL".to_owned();
    }
    if let Some(number) = word.as_fixnum() {
        return number.to_string();
    }
    if word.is_cons() {
        let car = ncl_object::car(context, word).map_or(Word::NIL, |car| car);
        return format!("(cons {} ...)", diag_word(context, car));
    }
    if let Ok(name) = ncl_object::symbol_name(context, word) {
        return ncl_compiler_front::form::word_string(context, name)
            .map_or_else(|_| "symbol".to_owned(), |name| format!("symbol {name}"));
    }
    ncl_compiler_front::form::word_string(context, word)
        .map_or_else(|_| "object".to_owned(), |text| format!("string {text:?}"))
}

fn publish_result(
    context: &mut ThreadContext,
    value: Word,
    values: &MultipleValues,
) -> NativeCallResult {
    if !values.is_explicit() {
        return publish_values(context, value, &[value]);
    }
    publish_values(context, value, values.as_slice())
}

fn publish_values(context: &mut ThreadContext, value: Word, words: &[Word]) -> NativeCallResult {
    if context.is_unwinding() {
        return error_result();
    }
    if let Err(error) = context.set_multiple_value_area(words) {
        context.set_pending(error);
        return error_result();
    }
    NativeCallResult {
        value: value.bits(),
        count: u64::try_from(words.len()).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::copy_extended_arguments;
    use ncl_object::ObjectError;

    #[test]
    fn rejects_invalid_large_rest_area_before_reserving_arguments() {
        let result = copy_extended_arguments([0; 4], 0, ncl_sys::CALL_ARGUMENTS_LIMIT);
        assert_eq!(result, Err(ObjectError::Layout));
    }
}
