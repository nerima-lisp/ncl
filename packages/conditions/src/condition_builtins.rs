//! Builtins for signalling and constructing conditions.

use crate::type_errors::type_error;
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, HeapRootedWords, LambdaList, MultipleValues,
    ObjectError, ObjectRef, Package, Parameter, ParameterType, Runtime, ThreadContext, Word,
    classify_object, make_cons, make_string, simple_vector_length, string_length, string_ref,
    symbol_name, symbol_value,
};

use crate::class::{class_name_string, class_named};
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
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("COERCE-CONDITION")),
        BuiltinImplementation::adapted(cerror, coerce_condition_builtin, |args| {
            Ok(args.as_slice().to_vec())
        }),
    )?;
    crate::handler_builtins::register(runtime, ctx)
}

/// `(ncl-ext::coerce-condition default-class datum &rest arguments)`: the
/// condition `SIGNAL`, `ERROR`, `CERROR` or `WARN` would signal for these
/// arguments.
fn coerce_condition_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let default_class = symbol_text(ctx, args.required(0)?)?;
    let datum = HeapRootedWord::new(ctx, args.required(1)?)?;
    let format_arguments = rest_arguments(ctx, args, 2)?;
    condition_argument(ctx, runtime, datum.get(), &default_class, &format_arguments)
}

fn cell_error_name_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    crate::slots::read_builtin_slot(ctx, runtime, args.required(0)?, "CELL-ERROR", "NAME")
}

fn unbound_slot_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    // Only `UNBOUND-SLOT` and its subclasses have an `INSTANCE` slot of the
    // built-in kind.
    crate::slots::read_builtin_slot(ctx, runtime, args.required(0)?, "UNBOUND-SLOT", "INSTANCE")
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

/// The condition class `designator` names: a condition class object itself, or
/// a symbol naming one. `None` for every other object.
pub fn condition_class_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designator: Word,
) -> Option<Word> {
    // A class object written into code as a literal is a copy of the
    // descriptor, so it is looked up again by its name.
    let name = if simple_vector_length(ctx, designator).is_ok() {
        class_name_string(ctx, designator)
            .ok()
            .and_then(|name| string_text(ctx, name))
    } else {
        symbol_text(ctx, designator).ok()
    };
    let class = name
        .and_then(|name| crate::condition_class(ctx, runtime, &name))
        .map(crate::ConditionClass::as_word);
    // A class outside the condition hierarchy need not have this shape.
    class.filter(|class| class_named(ctx, *class, "CONDITION").unwrap_or(false))
}

pub fn condition_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
    default_class: &str,
    format_arguments: &HeapRootedWords,
) -> Result<Word, ObjectError> {
    let value = HeapRootedWord::new(ctx, value)?;
    if is_condition(ctx, value.get()) {
        return Ok(value.get());
    }
    if is_format_control(ctx, value.get()) {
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
    match condition_class_designator(ctx, runtime, value.get()) {
        Some(class) => crate::slots::instantiate(ctx, runtime, class, format_arguments),
        None => Err(type_error(ctx, runtime, value.get(), "CONDITION")),
    }
}

/// Whether `value` is an instance of a class in the condition hierarchy.
fn is_condition(ctx: &ThreadContext, value: Word) -> bool {
    crate::condition_class_of(ctx, value)
        .is_ok_and(|class| class_named(ctx, class.as_word(), "CONDITION").unwrap_or(false))
}

/// Whether `value` is a format control: a string or a function.
fn is_format_control(ctx: &ThreadContext, value: Word) -> bool {
    string_text(ctx, value).is_some()
        || matches!(
            classify_object(ctx, value),
            ObjectRef::Function(_) | ObjectRef::Closure(_)
        )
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
    // A condition takes no further arguments.
    if is_condition(ctx, value.get()) && !format_arguments.as_slice().is_empty() {
        return Err(type_error(ctx, runtime, value.get(), "NULL"));
    }
    let condition = condition_argument(
        ctx,
        runtime,
        value.get(),
        "SIMPLE-WARNING",
        &format_arguments,
    )?;
    let class = crate::condition_class_of(ctx, condition).map_err(condition_object_error)?;
    if !class_named(ctx, class.as_word(), "WARNING")? {
        return Err(type_error(ctx, runtime, condition, "WARNING"));
    }
    let condition = HeapRootedWord::new(ctx, condition)?;
    let report = condition_report(ctx, condition.get());
    let matched = crate::handler::signal_muffleable(ctx, runtime, condition.get())
        .map_err(condition_object_error)?;
    if !matched {
        let message = report.or_else(|| string_text(ctx, value.get()));
        write_warning(ctx, runtime, &message.unwrap_or_default())?;
    }
    Ok(Word::NIL)
}

/// Write a warning's report to `*ERROR-OUTPUT*`, or to the process error
/// stream in a runtime without Lisp streams.
fn write_warning(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    message: &str,
) -> Result<(), ObjectError> {
    let text = format!("WARNING: {message}\n");
    let Some(write_string) = runtime.function(ctx, "COMMON-LISP", "WRITE-STRING") else {
        eprint!("{text}");
        return Ok(());
    };
    let write_string = HeapRootedWord::new(ctx, write_string)?;
    let string = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?;
    let string = HeapRootedWord::new(ctx, string)?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (variable, _) = Package::from_word(package).intern(ctx, runtime, "*ERROR-OUTPUT*")?;
    let stream = symbol_value(ctx, variable)?;
    ctx.invoke_condition_handler(write_string.get(), &[string.get(), stream])?;
    Ok(())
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
