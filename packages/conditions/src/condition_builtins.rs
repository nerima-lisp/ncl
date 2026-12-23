//! Builtins for signalling and constructing conditions.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, HeapRootedWords, Instance, LambdaList, LispError,
    MultipleValues, ObjectError, Package, Parameter, ParameterType, Runtime, ThreadContext, Word,
    make_cons, slot_ref, string_length, string_ref, symbol_name, typed::ConditionErrorData,
};

use crate::class::class_named;
use crate::report::condition_report;

pub const ONE_ANY: &[Parameter] = &[Parameter {
    name: BuiltinName::new("VALUE"),
    ty: ParameterType::Any,
}];
const CONDITION_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("CONDITION"),
    ty: ParameterType::Any,
};
const METHOD_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("METHOD"),
    ty: ParameterType::Any,
};
const FORMAT_CONTROL_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("FORMAT-CONTROL"),
    ty: ParameterType::Any,
};
const CONTINUE_FORMAT_CONTROL: Parameter = Parameter {
    name: BuiltinName::new("CONTINUE-FORMAT-CONTROL"),
    ty: ParameterType::Any,
};
const FORMAT_ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("FORMAT-ARGUMENT"),
    ty: ParameterType::Any,
};

pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let one = Builtin {
        lambda_list: LambdaList::fixed(ONE_ANY),
        convention: BuiltinConvention::Direct(Arity::exact(1)),
    };
    let condition_and_rest = Builtin {
        lambda_list: LambdaList::with_rest(&[CONDITION_ARGUMENT], FORMAT_ARGUMENT),
        convention: BuiltinConvention::Adapted,
    };
    let invalid_method_error = Builtin {
        lambda_list: LambdaList::with_rest(
            &[METHOD_ARGUMENT, FORMAT_CONTROL_ARGUMENT],
            FORMAT_ARGUMENT,
        ),
        convention: BuiltinConvention::Adapted,
    };
    let method_combination_error = Builtin {
        lambda_list: LambdaList::with_rest(&[FORMAT_CONTROL_ARGUMENT], FORMAT_ARGUMENT),
        convention: BuiltinConvention::Adapted,
    };
    let cerror = Builtin {
        lambda_list: LambdaList::with_rest(
            &[CONTINUE_FORMAT_CONTROL, CONDITION_ARGUMENT],
            FORMAT_ARGUMENT,
        ),
        convention: BuiltinConvention::Adapted,
    };
    for (name, implementation) in [
        (
            "SIGNAL",
            BuiltinImplementation::adapted(condition_and_rest, signal_builtin, |args| {
                Ok(args.as_slice().to_vec())
            }),
        ),
        (
            "ERROR",
            BuiltinImplementation::adapted(condition_and_rest, error_builtin, |args| {
                Ok(args.as_slice().to_vec())
            }),
        ),
        (
            "INVALID-METHOD-ERROR",
            BuiltinImplementation::adapted(
                invalid_method_error,
                invalid_method_error_builtin,
                |args| Ok(args.as_slice().to_vec()),
            ),
        ),
        (
            "METHOD-COMBINATION-ERROR",
            BuiltinImplementation::adapted(method_combination_error, error_builtin, |args| {
                Ok(args.as_slice().to_vec())
            }),
        ),
        (
            "WARN",
            BuiltinImplementation::adapted(condition_and_rest, warn_builtin, |args| {
                Ok(args.as_slice().to_vec())
            }),
        ),
        (
            "CELL-ERROR-NAME",
            BuiltinImplementation::direct(one, cell_error_name_builtin),
        ),
        (
            "UNBOUND-SLOT-INSTANCE",
            BuiltinImplementation::direct(one, unbound_slot_instance_builtin),
        ),
        (
            "CERROR",
            BuiltinImplementation::adapted(cerror, cerror_builtin, |args| {
                Ok(args.as_slice().to_vec())
            }),
        ),
    ] {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            implementation,
        )?;
    }
    crate::handler_builtins::register(runtime, ctx)
}

fn cell_error_name_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    slot_ref(ctx, Instance::from_word(args.required(0)?), 0)
}

fn unbound_slot_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition = args.required(0)?;
    if crate::condition_class_of(ctx, condition)
        .is_ok_and(|class| class_named(ctx, class.as_word(), "UNBOUND-SLOT").unwrap_or(false))
    {
        return slot_ref(ctx, Instance::from_word(condition), 1);
    }
    let datum = HeapRootedWord::new(ctx, condition)?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (expected_type, _) = Package::from_word(package).intern(ctx, runtime, "UNBOUND-SLOT")?;
    ctx.set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
        datum: datum.get(),
        expected_type,
    }));
    Err(ObjectError::TypeError)
}

pub const fn condition_object_error(error: crate::ConditionError) -> ObjectError {
    match error {
        crate::ConditionError::Object(error) => error,
        crate::ConditionError::Unhandled
        | crate::ConditionError::NotACondition
        | crate::ConditionError::RestartNotFound
        | crate::ConditionError::ChainCorrupt => ObjectError::Layout,
    }
}

pub fn condition_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
    default_class: &str,
    format_arguments: &HeapRootedWords,
) -> Result<Word, ObjectError> {
    let value = HeapRootedWord::new(ctx, value)?;
    if crate::condition_class_of(ctx, value.get()).is_ok() {
        return Ok(value.get());
    }
    if string_text(ctx, value.get()).is_some() {
        let class =
            crate::condition_class(ctx, runtime, default_class).ok_or(ObjectError::Layout)?;
        let class = HeapRootedWord::new(ctx, class.as_word())?;
        let arguments = argument_list(ctx, runtime, format_arguments)?;
        return crate::make_condition(
            ctx,
            runtime,
            crate::ConditionClass::from_word(class.get()),
            &[value.get(), arguments],
        )
        .map_err(condition_object_error);
    }
    let class_name = symbol_text(ctx, value.get())?;
    let class = crate::condition_class(ctx, runtime, &class_name).ok_or(ObjectError::TypeError)?;
    crate::slots::instantiate(ctx, runtime, class.as_word(), format_arguments)
}

fn argument_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &HeapRootedWords,
) -> Result<Word, ObjectError> {
    let list = HeapRootedWord::new(ctx, Word::NIL)?;
    for value in values.as_slice().iter().rev() {
        list.set(make_cons(ctx, runtime, value.get(), list.get())?);
    }
    Ok(list.get())
}

pub fn rest_arguments(
    ctx: &ThreadContext,
    args: &BuiltinArgs<'_>,
    start: usize,
) -> Result<HeapRootedWords, ObjectError> {
    let values = (start..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::Layout))
        .collect::<Result<Vec<_>, _>>()?;
    HeapRootedWords::new(ctx, &values)
}

fn signal_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = HeapRootedWord::new(ctx, args.required(0)?)?;
    let format_arguments = rest_arguments(ctx, args, 1)?;
    let condition = condition_argument(
        ctx,
        runtime,
        value.get(),
        "SIMPLE-CONDITION",
        &format_arguments,
    )?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    match crate::signal(ctx, condition.get()) {
        Ok(()) | Err(crate::ConditionError::Unhandled) => Ok(Word::NIL),
        Err(error) => Err(condition_object_error(error)),
    }
}

fn error_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = HeapRootedWord::new(ctx, args.required(0)?)?;
    let format_arguments = rest_arguments(ctx, args, 1)?;
    signal_error_condition(ctx, runtime, &value, &format_arguments)
}

fn invalid_method_error_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let _method = HeapRootedWord::new(ctx, args.required(0)?)?;
    let format_control = HeapRootedWord::new(ctx, args.required(1)?)?;
    let format_arguments = rest_arguments(ctx, args, 2)?;
    signal_error_condition(ctx, runtime, &format_control, &format_arguments)
}

fn signal_error_condition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: &HeapRootedWord,
    format_arguments: &HeapRootedWords,
) -> Result<Word, ObjectError> {
    let condition =
        condition_argument(ctx, runtime, value.get(), "SIMPLE-ERROR", format_arguments)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let report = condition_report(ctx, condition.get());
    let result = crate::error(ctx, condition.get()).map_err(|error| match error {
        crate::ConditionError::Unhandled => {
            // check-added-lines: allow(unsupported) preserve unhandled condition propagation
            ObjectError::Unsupported
        }
        error @ (crate::ConditionError::NotACondition
        | crate::ConditionError::RestartNotFound
        | crate::ConditionError::ChainCorrupt
        | crate::ConditionError::Object(_)) => condition_object_error(error),
    });
    match result {
        Ok(()) => Ok(Word::NIL),
        // check-added-lines: allow(unsupported) report unhandled condition
        Err(ObjectError::Unsupported) => {
            ctx.set_pending_condition(condition.get());
            // check-added-lines: allow(unsupported) report unhandled condition
            // check-added-lines: allow(unsupported) report unhandled condition
            if let Some(message) = report.or_else(|| string_text(ctx, value.get())) {
                eprintln!("{message}");
            }
            // check-added-lines: allow(unsupported) unhandled condition propagation
            Err(ObjectError::Unsupported) // check-added-lines: allow(unsupported) propagate unhandled condition
        }
        Err(error) => Err(error),
    }
}

fn warn_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = HeapRootedWord::new(ctx, args.required(0)?)?;
    let format_arguments = rest_arguments(ctx, args, 1)?;
    let condition = condition_argument(
        ctx,
        runtime,
        value.get(),
        "SIMPLE-WARNING",
        &format_arguments,
    )?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let report = condition_report(ctx, condition.get());
    let matched = crate::handler::signal_muffleable(ctx, runtime, condition.get())
        .map_err(condition_object_error);
    match matched {
        Ok(true) => Ok(Word::NIL),
        Ok(false) => {
            let message = report.or_else(|| string_text(ctx, value.get()));
            match message {
                Some(message) => eprintln!("WARNING: {message}"),
                None => eprintln!("WARNING:"),
            }
            Ok(Word::NIL)
        }
        Err(error) => Err(error),
    }
}

fn cerror_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let datum = HeapRootedWord::new(ctx, args.required(1)?)?;
    let format_arguments = rest_arguments(ctx, args, 2)?;
    let condition =
        condition_argument(ctx, runtime, datum.get(), "SIMPLE-ERROR", &format_arguments)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let continue_args = argument_list(ctx, runtime, &format_arguments)?;
    let continue_args = HeapRootedWord::new(ctx, continue_args)?;
    match crate::cerror(ctx, runtime, continue_args.get(), condition.get()) {
        Ok(()) => Ok(Word::NIL),
        Err(crate::ConditionError::Unhandled) => {
            ctx.set_pending_condition(condition.get());
            let message =
                condition_report(ctx, condition.get()).or_else(|| string_text(ctx, datum.get()));
            if let Some(message) = message {
                eprintln!("{message}");
            }
            // check-added-lines: allow(unsupported) propagate unhandled condition
            Err(ObjectError::Unsupported)
        }
        Err(error) => Err(condition_object_error(error)),
    }
}

pub fn symbol_text(ctx: &ThreadContext, symbol: Word) -> Result<String, ObjectError> {
    let name = symbol_name(ctx, symbol)?;
    let length = string_length(ctx, name)?;
    let mut text = String::with_capacity(length);
    for index in 0..length {
        text.push(string_ref(ctx, name, index)?);
    }
    Ok(text)
}

pub fn string_text(ctx: &ThreadContext, value: Word) -> Option<String> {
    let length = string_length(ctx, value).ok()?;
    let mut text = String::with_capacity(length);
    for index in 0..length {
        text.push(string_ref(ctx, value, index).ok()?);
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::condition_object_error;
    use crate::ConditionError;
    use ncl_object::ObjectError;

    #[test]
    fn condition_errors_preserve_object_error_and_map_system_failures() {
        assert_eq!(
            condition_object_error(ConditionError::Object(ObjectError::TypeError)),
            ObjectError::TypeError
        );
        for error in [
            ConditionError::Unhandled,
            ConditionError::NotACondition,
            ConditionError::RestartNotFound,
            ConditionError::ChainCorrupt,
        ] {
            assert_eq!(condition_object_error(error), ObjectError::Layout);
        }
    }
}
