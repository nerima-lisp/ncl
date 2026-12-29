//! The `MAKE-CONDITION`/restart-protocol builtins and the fixed-slot
//! condition accessors (C2).
//!
//! These are thin Lisp-callable wrappers over the record-chain primitives in
//! [`crate::restart`] and the slot-initarg metadata in [`crate::slots`].

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, HeapRootedWords, LambdaList, MultipleValues,
    ObjectError, ObjectRef, Package, Parameter, ParameterType, Runtime, ThreadContext, Word,
    classify_object,
};

use crate::ConditionError;
use crate::condition_builtins::condition_class_designator;
use crate::restart::{applicable_restart, invoke_restart, restart_argument};
use crate::type_errors::type_error;

const DESIGNATOR: Parameter = Parameter {
    name: BuiltinName::new("DESIGNATOR"),
    ty: ParameterType::Any,
};
const ARGUMENT: Parameter = Parameter {
    name: BuiltinName::new("ARGUMENT"),
    ty: ParameterType::Any,
};
const REST: Parameter = Parameter {
    name: BuiltinName::new("REST"),
    ty: ParameterType::Any,
};
const CONDITION: &[Parameter] = &[Parameter {
    name: BuiltinName::new("CONDITION"),
    ty: ParameterType::Any,
}];

pub const fn condition_object_error(error: ConditionError) -> ObjectError {
    match error {
        ConditionError::Object(error) => error,
        ConditionError::RestartNotFound => ObjectError::ControlError,
        ConditionError::Unhandled
        | ConditionError::NotACondition
        | ConditionError::ChainCorrupt => ObjectError::Layout,
    }
}

fn rest_arguments(
    ctx: &ThreadContext,
    args: &BuiltinArgs<'_>,
    start: usize,
) -> Result<HeapRootedWords, ObjectError> {
    let values = (start..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::Layout))
        .collect::<Result<Vec<_>, _>>()?;
    HeapRootedWords::new(ctx, &values)
}

fn is_symbol(ctx: &ThreadContext, value: Word) -> bool {
    matches!(classify_object(ctx, value), ObjectRef::Symbol(_))
}

/// The identity [`ncl_object::KeywordAdapter`]: every builtin registered here
/// takes a fixed head plus `&rest`, so there is nothing for a keyword
/// adapter to do beyond passing the argument vector through unchanged. The
/// `Result` wrapper is part of the `KeywordAdapter` function-pointer type,
/// not a choice made here.
#[expect(
    clippy::unnecessary_wraps,
    reason = "KeywordAdapter requires a Result-returning callback even when this adapter only copies arguments."
)]
fn identity_adapter(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    Ok(args.as_slice().to_vec())
}

/// `(make-condition type &rest initargs)`.
fn make_condition_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = HeapRootedWord::new(ctx, args.required(0)?)?;
    let initargs = rest_arguments(ctx, args, 1)?;
    match condition_class_designator(ctx, runtime, designator.get()) {
        Some(class) => crate::slots::instantiate(ctx, runtime, class, &initargs),
        None => Err(type_error(ctx, runtime, designator.get(), "CONDITION")),
    }
}

/// `(invoke-restart restart-designator &rest arguments)`.
fn invoke_restart_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = HeapRootedWord::new(ctx, args.required(0)?)?;
    let arguments = rest_arguments(ctx, args, 1)?;
    let restart = if is_symbol(ctx, designator.get()) {
        applicable_restart(ctx, designator.get(), Word::NIL)
            .map_err(condition_object_error)?
            .ok_or(ObjectError::ControlError)?
    } else {
        restart_argument(ctx, runtime, designator.get())?
    };
    let words = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    invoke_restart(ctx, restart, &words).map_err(condition_object_error)
}

/// `(find-restart name-or-restart &optional condition)`.
fn find_restart_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    let condition = args.get(1).unwrap_or(Word::NIL);
    if !is_symbol(ctx, designator) {
        let designator = HeapRootedWord::new(ctx, designator)?;
        let restarts =
            crate::restart::applicable_restarts(ctx, condition).map_err(condition_object_error)?;
        return Ok(restarts
            .iter()
            .find(|restart| restart.get() == designator.get())
            .map_or(Word::NIL, HeapRootedWord::get));
    }
    applicable_restart(ctx, designator, condition)
        .map(|found| found.unwrap_or(Word::NIL))
        .map_err(condition_object_error)
}

/// `(compute-restarts &optional condition)`.
fn compute_restarts_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition = args.get(0).unwrap_or(Word::NIL);
    crate::restart::compute_restarts_for(ctx, runtime, condition).map_err(condition_object_error)
}

/// `(restart-name restart)`. A restart this crate names by a string answers the
/// `COMMON-LISP` symbol of that name.
fn restart_name_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let restart = restart_argument(ctx, runtime, args.required(0)?)?;
    let name = crate::restart_name(ctx, restart).map_err(condition_object_error)?;
    if name == Word::NIL || is_symbol(ctx, name) {
        return Ok(name);
    }
    let name = HeapRootedWord::new(ctx, name)?;
    let length = ncl_object::string_length(ctx, name.get())?;
    let mut text = String::with_capacity(length);
    for index in 0..length {
        text.push(ncl_object::string_ref(ctx, name.get(), index)?);
    }
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Package::from_word(package)
        .intern(ctx, runtime, &text)
        .map(|(symbol, _)| symbol)
}

/// What a restart shorthand does when no restart of its name applies.
#[derive(Clone, Copy)]
enum Absent {
    ReturnNil,
    ControlError,
}

/// Invoke the `COMMON-LISP` restart `name` applicable to `condition`, backing
/// `USE-VALUE`/`STORE-VALUE`/`CONTINUE`/`ABORT`/`MUFFLE-WARNING`.
fn invoke_named_restart(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &HeapRootedWords,
    condition: Option<Word>,
    absent: Absent,
) -> Result<Word, ObjectError> {
    let condition = HeapRootedWord::new(ctx, condition.unwrap_or(Word::NIL))?;
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    let restart =
        applicable_restart(ctx, symbol, condition.get()).map_err(condition_object_error)?;
    let Some(restart) = restart else {
        return match absent {
            Absent::ReturnNil => Ok(Word::NIL),
            Absent::ControlError => Err(ObjectError::ControlError),
        };
    };
    let words = arguments
        .iter()
        .map(HeapRootedWord::get)
        .collect::<Vec<_>>();
    invoke_restart(ctx, restart, &words).map_err(condition_object_error)
}

macro_rules! named_restart_shorthand {
    ($fn_name:ident, $restart_name:literal, forward_value) => {
        fn $fn_name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            let arguments = HeapRootedWords::new(ctx, &[args.required(0)?])?;
            invoke_named_restart(
                ctx,
                runtime,
                $restart_name,
                &arguments,
                args.get(1),
                Absent::ReturnNil,
            )
        }
    };
    ($fn_name:ident, $restart_name:literal, $absent:expr) => {
        fn $fn_name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            let arguments = HeapRootedWords::default();
            invoke_named_restart(
                ctx,
                runtime,
                $restart_name,
                &arguments,
                args.get(0),
                $absent,
            )
        }
    };
}

named_restart_shorthand!(use_value_builtin, "USE-VALUE", forward_value);
named_restart_shorthand!(store_value_builtin, "STORE-VALUE", forward_value);
named_restart_shorthand!(continue_builtin, "CONTINUE", Absent::ReturnNil);
named_restart_shorthand!(abort_builtin, "ABORT", Absent::ControlError);
named_restart_shorthand!(
    muffle_warning_builtin,
    "MUFFLE-WARNING",
    Absent::ControlError
);

/// `(ncl-ext::push-restart name function report interactive test)`, backing
/// `RESTART-BIND`/`RESTART-CASE`/`WITH-SIMPLE-RESTART`'s expansion exactly as
/// `NCL-EXT::PUSH-HANDLER` backs `HANDLER-BIND`'s.
fn push_restart_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    let function = args.required(1)?;
    let report = args.required(2)?;
    let interactive = args.required(3)?;
    let test = args.required(4)?;
    crate::push_restart(ctx, runtime, name, function, report, interactive, test)
        .map(crate::RestartRecord::as_word)
        .map_err(condition_object_error)
}

/// `(ncl-ext::pop-restart token)`.
fn pop_restart_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    crate::pop_restart(ctx, crate::RestartRecord::from_word(args.required(0)?));
    Ok(Word::NIL)
}

macro_rules! slot_reader {
    ($function:ident, $class:literal, $slot:literal) => {
        fn $function(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            crate::slots::read_builtin_slot(ctx, runtime, args.required(0)?, $class, $slot)
        }
    };
}
slot_reader!(type_error_datum_builtin, "TYPE-ERROR", "DATUM");
slot_reader!(
    type_error_expected_type_builtin,
    "TYPE-ERROR",
    "EXPECTED-TYPE"
);
slot_reader!(format_control_builtin, "SIMPLE-CONDITION", "FORMAT-CONTROL");
slot_reader!(
    format_arguments_builtin,
    "SIMPLE-CONDITION",
    "FORMAT-ARGUMENTS"
);
slot_reader!(
    arithmetic_operation_builtin,
    "ARITHMETIC-ERROR",
    "OPERATION"
);
slot_reader!(arithmetic_operands_builtin, "ARITHMETIC-ERROR", "OPERANDS");

/// Register `MAKE-CONDITION`, the restart protocol, and the fixed-slot
/// condition accessors.
///
/// # Errors
/// Returns an object-layer error when registration fails.
pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let one = Builtin {
        lambda_list: LambdaList::fixed(CONDITION),
        convention: BuiltinConvention::Direct(Arity::exact(1)),
    };
    register_common_lisp_builtins(runtime, ctx, one)?;
    register_ncl_ext_builtins(runtime, ctx, one)
}

/// Register the `COMMON-LISP`-package restart-protocol and condition-accessor
/// builtins (`MAKE-CONDITION` through `ARITHMETIC-ERROR-OPERANDS`).
fn register_common_lisp_builtins(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    one: Builtin,
) -> Result<(), ObjectError> {
    let designator_and_rest = Builtin {
        lambda_list: LambdaList::with_rest(&[DESIGNATOR], REST),
        convention: BuiltinConvention::Adapted,
    };
    let value_and_rest = Builtin {
        lambda_list: LambdaList::with_rest(&[ARGUMENT], REST),
        convention: BuiltinConvention::Adapted,
    };
    let rest_only = Builtin {
        lambda_list: LambdaList::with_rest(&[], REST),
        convention: BuiltinConvention::Adapted,
    };
    for (name, implementation) in [
        (
            "MAKE-CONDITION",
            BuiltinImplementation::adapted(
                designator_and_rest,
                make_condition_builtin,
                identity_adapter,
            ),
        ),
        (
            "INVOKE-RESTART",
            BuiltinImplementation::adapted(
                designator_and_rest,
                invoke_restart_builtin,
                identity_adapter,
            ),
        ),
        (
            "FIND-RESTART",
            BuiltinImplementation::adapted(
                designator_and_rest,
                find_restart_builtin,
                identity_adapter,
            ),
        ),
        (
            "COMPUTE-RESTARTS",
            BuiltinImplementation::adapted(rest_only, compute_restarts_builtin, identity_adapter),
        ),
        (
            "RESTART-NAME",
            BuiltinImplementation::direct(one, restart_name_builtin),
        ),
        (
            "USE-VALUE",
            BuiltinImplementation::adapted(value_and_rest, use_value_builtin, identity_adapter),
        ),
        (
            "STORE-VALUE",
            BuiltinImplementation::adapted(value_and_rest, store_value_builtin, identity_adapter),
        ),
        (
            "CONTINUE",
            BuiltinImplementation::adapted(rest_only, continue_builtin, identity_adapter),
        ),
        (
            "ABORT",
            BuiltinImplementation::adapted(rest_only, abort_builtin, identity_adapter),
        ),
        (
            "MUFFLE-WARNING",
            BuiltinImplementation::adapted(rest_only, muffle_warning_builtin, identity_adapter),
        ),
        (
            "TYPE-ERROR-DATUM",
            BuiltinImplementation::direct(one, type_error_datum_builtin),
        ),
        (
            "TYPE-ERROR-EXPECTED-TYPE",
            BuiltinImplementation::direct(one, type_error_expected_type_builtin),
        ),
        (
            "SIMPLE-CONDITION-FORMAT-CONTROL",
            BuiltinImplementation::direct(one, format_control_builtin),
        ),
        (
            "SIMPLE-CONDITION-FORMAT-ARGUMENTS",
            BuiltinImplementation::direct(one, format_arguments_builtin),
        ),
        (
            "ARITHMETIC-ERROR-OPERATION",
            BuiltinImplementation::direct(one, arithmetic_operation_builtin),
        ),
        (
            "ARITHMETIC-ERROR-OPERANDS",
            BuiltinImplementation::direct(one, arithmetic_operands_builtin),
        ),
    ] {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            implementation,
        )?;
    }
    Ok(())
}

/// Register `NCL-EXT::PUSH-RESTART`/`NCL-EXT::POP-RESTART`, the two
/// primitives `RESTART-BIND`/`RESTART-CASE`/`WITH-SIMPLE-RESTART` expand
/// onto (see `ncl-lib-macros`).
fn register_ncl_ext_builtins(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    one: Builtin,
) -> Result<(), ObjectError> {
    let five = Builtin {
        lambda_list: LambdaList::fixed(&[
            DESIGNATOR, DESIGNATOR, DESIGNATOR, DESIGNATOR, DESIGNATOR,
        ]),
        convention: BuiltinConvention::Direct(Arity::exact(5)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("PUSH-RESTART")),
        BuiltinImplementation::direct(five, push_restart_builtin),
    )?;
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclExt, BuiltinName::new("POP-RESTART")),
        BuiltinImplementation::direct(one, pop_restart_builtin),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_restart_rejects_an_unregistered_context() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        let words = [Word::fixnum(1)];
        let args = BuiltinArgs::new(&words);
        assert_eq!(
            find_restart_builtin(&mut ctx, &runtime, &args, &mut MultipleValues::new()),
            Err(ObjectError::Layout)
        );
        Ok(())
    }
}
