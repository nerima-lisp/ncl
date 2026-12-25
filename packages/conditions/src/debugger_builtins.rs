//! Restart association, interactive restart invocation, and entry to the
//! debugger.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, HeapRootedWords, LambdaList,
    MultipleValues, ObjectError, ObjectRef, Package, Parameter, ParameterType, Runtime,
    RustBuiltin, ThreadContext, Word, car, cdr, classify_object, make_cons, make_string,
    set_symbol_value, simple_vector_ref, simple_vector_set, symbol_function, symbol_value,
};

use crate::condition_builtins::{condition_argument, rest_arguments};
use crate::restart_builtins::{condition_object_error, symbol_text};

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const ONE: &[Parameter] = &[parameter("VALUE")];
const TWO: &[Parameter] = &[parameter("CONDITION"), parameter("RESTARTS")];
const REST: Parameter = parameter("ARGUMENTS");
/// The variables `register` sets to `NIL`.
const NIL_VARIABLES: [&str; 2] = ["*BREAK-ON-SIGNALS*", "*DEBUGGER-HOOK*"];

/// `(ncl-ext::associate-restarts condition restarts)`.
fn associate_restarts(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition = HeapRootedWord::new(ctx, args.required(0)?)?;
    let cursor = HeapRootedWord::new(ctx, args.required(1)?)?;
    while cursor.get() != Word::NIL {
        let restart = car(ctx, cursor.get())?;
        let previous = simple_vector_ref(ctx, restart, crate::records::RESTART_CONDITIONS)?;
        let associated = make_cons(ctx, runtime, condition.get(), previous)?;
        let restart = car(ctx, cursor.get())?;
        simple_vector_set(ctx, restart, crate::records::RESTART_CONDITIONS, associated)?;
        cursor.set(cdr(ctx, cursor.get())?);
    }
    Ok(Word::NIL)
}

/// `(ncl-ext::dissociate-restarts restarts)`: undo the matching
/// `ASSOCIATE-RESTARTS`, which the expansion nests properly.
fn dissociate_restarts(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut cursor = args.required(0)?;
    while cursor != Word::NIL {
        let restart = car(ctx, cursor)?;
        let associated = simple_vector_ref(ctx, restart, crate::records::RESTART_CONDITIONS)?;
        let previous = cdr(ctx, associated)?;
        simple_vector_set(ctx, restart, crate::records::RESTART_CONDITIONS, previous)?;
        cursor = cdr(ctx, cursor)?;
    }
    Ok(Word::NIL)
}

fn invoke_restart_interactively(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    let restart = if matches!(classify_object(ctx, designator), ObjectRef::Symbol(_)) {
        let text = symbol_text(ctx, designator)?;
        let name = make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?;
        crate::find_restart(ctx, name)
            .map_err(condition_object_error)?
            .ok_or(ObjectError::ControlError)?
    } else {
        designator
    };
    let restart = HeapRootedWord::new(ctx, restart)?;
    let interactive = simple_vector_ref(ctx, restart.get(), crate::records::RESTART_INTERACTIVE)?;
    let arguments = if interactive == Word::NIL {
        Word::NIL
    } else {
        let function = function_designated(ctx, interactive)?.ok_or(ObjectError::TypeError)?;
        ctx.invoke_condition_handler(function, &[])?
    };
    let mut cursor = arguments;
    let mut words = HeapRootedWords::new(ctx, &[])?;
    while cursor != Word::NIL {
        words.push(ctx, car(ctx, cursor)?)?;
        cursor = cdr(ctx, cursor)?;
    }
    let words = words.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    crate::invoke_restart(ctx, restart.get(), &words).map_err(condition_object_error)
}

/// The function `designator` names, when it names one.
fn function_designated(ctx: &ThreadContext, designator: Word) -> Result<Option<Word>, ObjectError> {
    let function = if matches!(classify_object(ctx, designator), ObjectRef::Symbol(_)) {
        symbol_function(ctx, designator)?
    } else {
        designator
    };
    Ok(FunctionObject::try_from(function)
        .ok()
        .map(FunctionObject::as_word))
}

fn common_lisp_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Package::from_word(package)
        .intern(ctx, runtime, name)
        .map(|(symbol, _)| symbol)
}

/// Report `condition` as unhandled. No interactive debugger exists, so this is
/// the same propagation `ERROR` uses and it never returns normally.
fn abort_unhandled(ctx: &mut ThreadContext, condition: Word, report: &str) -> ObjectError {
    ctx.set_pending_condition(condition);
    eprintln!("{report}");
    // check-added-lines: allow(unsupported) propagate unhandled condition
    ObjectError::Unsupported
}

fn invoke_debugger(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let condition = HeapRootedWord::new(ctx, args.required(0)?)?;
    let symbol = common_lisp_symbol(ctx, runtime, "*DEBUGGER-HOOK*")?;
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    let hook = HeapRootedWord::new(ctx, symbol_value(ctx, symbol.get())?)?;
    if let Some(function) = function_designated(ctx, hook.get())? {
        set_symbol_value(ctx, symbol.get(), Word::NIL)?;
        let result = ctx.invoke_condition_handler(function, &[condition.get(), hook.get()]);
        set_symbol_value(ctx, symbol.get(), hook.get())?;
        result?;
    }
    let report = crate::condition_report(ctx, condition.get());
    Err(abort_unhandled(
        ctx,
        condition.get(),
        report.as_deref().unwrap_or("debugger invoked"),
    ))
}

/// `(break &optional format-control &rest format-arguments)`.
fn break_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let control = match args.get(0) {
        Some(control) => control,
        None => make_string(ctx, runtime, &['B', 'r', 'e', 'a', 'k'])?,
    };
    let control = HeapRootedWord::new(ctx, control)?;
    let arguments = rest_arguments(ctx, args, 1)?;
    let condition =
        condition_argument(ctx, runtime, control.get(), "SIMPLE-CONDITION", &arguments)?;
    let condition = HeapRootedWord::new(ctx, condition)?;
    let report = crate::condition_report(ctx, condition.get());
    Err(abort_unhandled(
        ctx,
        condition.get(),
        report.as_deref().unwrap_or("Break"),
    ))
}

fn define(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: BuiltinPackage,
    name: &'static str,
    implementation: BuiltinImplementation,
) -> Result<(), ObjectError> {
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(package, BuiltinName::new(name)),
            implementation,
        )
        .map(drop)
}

/// Register the builtins of this module and set `*BREAK-ON-SIGNALS*` and `*DEBUGGER-HOOK*` to `NIL`.
///
/// # Errors
/// Returns an object-layer error when registration fails.
pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    for name in NIL_VARIABLES {
        let symbol = common_lisp_symbol(ctx, runtime, name)?;
        set_symbol_value(ctx, symbol, Word::NIL)?;
    }
    let fixed: [(BuiltinPackage, &str, &'static [Parameter], u8, RustBuiltin); 4] = [
        (
            BuiltinPackage::NclExt,
            "ASSOCIATE-RESTARTS",
            TWO,
            2,
            associate_restarts,
        ),
        (
            BuiltinPackage::NclExt,
            "DISSOCIATE-RESTARTS",
            ONE,
            1,
            dissociate_restarts,
        ),
        (
            BuiltinPackage::CommonLisp,
            "INVOKE-RESTART-INTERACTIVELY",
            ONE,
            1,
            invoke_restart_interactively,
        ),
        (
            BuiltinPackage::CommonLisp,
            "INVOKE-DEBUGGER",
            ONE,
            1,
            invoke_debugger,
        ),
    ];
    for (package, name, required, arity, callback) in fixed {
        let builtin = Builtin {
            lambda_list: LambdaList::fixed(required),
            convention: BuiltinConvention::Direct(Arity::exact(arity)),
        };
        define(
            ctx,
            runtime,
            package,
            name,
            BuiltinImplementation::direct(builtin, callback),
        )?;
    }
    let variadic = Builtin {
        lambda_list: LambdaList::with_rest(&[], REST),
        convention: BuiltinConvention::Adapted,
    };
    define(
        ctx,
        runtime,
        BuiltinPackage::CommonLisp,
        "BREAK",
        BuiltinImplementation::adapted(variadic, break_builtin, |args| {
            Ok(args.as_slice().to_vec())
        }),
    )
}
