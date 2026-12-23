//! Lisp builtins over the mutex operations.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, LambdaList, MultipleValues, ObjectError, Parameter, ParameterType,
    Runtime, ThreadContext, Word, string_length, string_ref,
};

use crate::{MutexKind, ThreadError, decode_timeout, get_mutex, make_mutex, release_mutex};

const NAME: Parameter = Parameter {
    name: BuiltinName::new("NAME"),
    ty: ParameterType::Any,
};
const RECURSIVE: Parameter = Parameter {
    name: BuiltinName::new("RECURSIVE"),
    ty: ParameterType::Any,
};
const MUTEX: Parameter = Parameter {
    name: BuiltinName::new("MUTEX"),
    ty: ParameterType::Any,
};
const TIMEOUT: Parameter = Parameter {
    name: BuiltinName::new("TIMEOUT"),
    ty: ParameterType::Any,
};

/// Install `MUTEX-MAKE`, `MUTEX-LOCK`, `MUTEX-TRY-LOCK`, and `MUTEX-UNLOCK`.
pub(super) fn install(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    let builtins: &[(&str, u8, &'static [Parameter], ncl_object::RustBuiltin)] = &[
        ("MUTEX-MAKE", 2, &[NAME, RECURSIVE], mutex_make),
        ("MUTEX-LOCK", 2, &[MUTEX, TIMEOUT], mutex_lock),
        ("MUTEX-TRY-LOCK", 1, &[MUTEX], mutex_try_lock),
        ("MUTEX-UNLOCK", 1, &[MUTEX], mutex_unlock),
    ];
    for &(name, arity, params, function) in builtins {
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::NclThreads, BuiltinName::new(name)),
            BuiltinImplementation::direct(
                Builtin {
                    lambda_list: LambdaList::fixed(params),
                    convention: BuiltinConvention::Direct(Arity::exact(arity)),
                },
                function,
            ),
        )?;
    }
    Ok(())
}

const fn object_error(error: ThreadError) -> ObjectError {
    match error {
        ThreadError::Object(error) => error,
        ThreadError::NotAThread
        | ThreadError::NotAMutex
        | ThreadError::NotASemaphore
        | ThreadError::NotAWaitQueue
        | ThreadError::NotATimer
        | ThreadError::NotARwLock
        | ThreadError::NotAProcess => ObjectError::TypeError,
        ThreadError::MissingClass => ObjectError::Layout,
        ThreadError::RootStackCorrupted => ObjectError::RootStackCorrupted,
        ThreadError::Condition(_)
        | ThreadError::NotRunning
        | ThreadError::JoinTimeout
        | ThreadError::Timeout
        | ThreadError::Interrupted
        | ThreadError::Deadlock
        | ThreadError::SpawnFailed => ObjectError::ControlError,
    }
}

/// `(mutex-make name recursive)`; a NIL name is stored as the empty string.
fn mutex_make(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    let name = if name == Word::NIL {
        String::new()
    } else {
        (0..string_length(ctx, name)?)
            .map(|index| string_ref(ctx, name, index))
            .collect::<Result<String, _>>()?
    };
    let kind = if args.required(1)? == Word::NIL {
        MutexKind::NonRecursive
    } else {
        MutexKind::Recursive
    };
    make_mutex(ctx, runtime, &name, kind).map_err(object_error)
}

/// `(mutex-lock mutex timeout)`: T once held, NIL when `timeout` expires.
fn mutex_lock(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mutex = args.required(0)?;
    let timeout = decode_timeout(ctx, args.required(1)?).map_err(object_error)?;
    match get_mutex(ctx, mutex, true, timeout) {
        Err(ThreadError::Timeout) => Ok(Word::NIL),
        result => result.map_err(object_error),
    }
}

fn mutex_try_lock(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    get_mutex(ctx, args.required(0)?, false, None).map_err(object_error)
}

fn mutex_unlock(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    release_mutex(ctx, args.required(0)?).map_err(object_error)?;
    Ok(Word::NIL)
}

#[cfg(test)]
#[path = "../../tests/support/mutex.rs"]
mod tests;
