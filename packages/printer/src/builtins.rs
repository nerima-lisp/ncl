//! Registration of the printer's owned symbols and its dispatch table.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinFunctionCaller, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, FunctionArguments, FunctionCaller,
    FunctionDesignator, FunctionObject, HeapRootedWord, HeapRootedWords, LambdaList,
    MultipleValues, ObjectError, ObjectRef, Package, Parameter, ParameterType, Runtime,
    ThreadContext, Word, classify_object, pop_root, push_root, set_symbol_special,
    set_symbol_value, symbol_value, with_roots,
};

use crate::circle::scope::IndependentOutput;
use crate::dispatch::{current_dispatch, default_table};
use crate::opaque::builtin_error;
use crate::{PrintOptions, write_to_string};

#[path = "builtins/pretty_table.rs"]
mod pretty_table;
#[path = "builtins/structure.rs"]
mod structure;
use pretty_table::{pretty_builtin, register_adapted};
use structure::invoke_structure_print_function;

/// The `(package, name)` functions `ncl-printer` owns.
const FUNCTIONS: [(&str, &str); 26] = [
    ("COMMON-LISP", "COPY-PPRINT-DISPATCH"),
    ("COMMON-LISP", "PPRINT"),
    ("COMMON-LISP", "PPRINT-DISPATCH"),
    ("COMMON-LISP", "PPRINT-FILL"),
    ("COMMON-LISP", "PPRINT-INDENT"),
    ("COMMON-LISP", "PPRINT-LINEAR"),
    ("COMMON-LISP", "PPRINT-NEWLINE"),
    ("COMMON-LISP", "PPRINT-TAB"),
    ("COMMON-LISP", "PPRINT-TABULAR"),
    ("COMMON-LISP", "PRIN1"),
    ("COMMON-LISP", "PRIN1-TO-STRING"),
    ("COMMON-LISP", "PRINC"),
    ("COMMON-LISP", "PRINC-TO-STRING"),
    ("COMMON-LISP", "PRINT"),
    ("COMMON-LISP", "PRINT-NOT-READABLE-OBJECT"),
    ("COMMON-LISP", "PRINT-OBJECT"),
    ("COMMON-LISP", "SET-PPRINT-DISPATCH"),
    ("COMMON-LISP", "WRITE-TO-STRING"),
    ("NCL-EXT", "%PPRINT-DEFAULT"),
    ("NCL-EXT", "%PPRINT-EXHAUSTED-P"),
    ("NCL-EXT", "%PPRINT-LOGICAL-BLOCK"),
    ("NCL-EXT", "%PPRINT-POP"),
    ("NCL-EXT", "%WRITE"),
    ("NCL-EXT", "OBJECT-IDENTITY"),
    ("NCL-EXT", "PRINT-SYMBOL-WITH-PREFIX"),
    ("NCL-EXT", "PRINT-UNREADABLY"),
];

const OBJECT_PARAMETER: Parameter = Parameter {
    name: BuiltinName::new("OBJECT"),
    ty: ParameterType::Any,
};
const STREAM_PARAMETER: Parameter = Parameter {
    name: BuiltinName::new("OUTPUT-STREAM"),
    ty: ParameterType::Any,
};

/// The `(package, name)` special variables `ncl-printer` owns.
const VARIABLES: [(&str, &str); 4] = [
    ("COMMON-LISP", "*PRINT-PPRINT-DISPATCH*"),
    ("COMMON-LISP", "*PRINT-READABLY*"),
    ("NCL-EXT", "*PRINT-CIRCLE-NOT-SHARED*"),
    ("NCL-EXT", "*PRINT-VECTOR-LENGTH*"),
];

/// Register every symbol `ncl-printer` owns with `runtime`.
///
/// Implemented functions are registered as callable builtins; the remaining
/// function symbols keep unbound placeholders. The owned variables are
/// interned, marked special, and initialised:
/// `*PRINT-PPRINT-DISPATCH*` to an empty dispatch table, the rest to `NIL`.
///
/// # Errors
///
/// Returns an [`ObjectError`] when a package cannot be created, an allocation
/// fails, or a symbol flag cannot be written.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    for package in ["COMMON-LISP", "NCL-EXT"] {
        runtime.ensure_package(ctx, package)?;
    }
    for (package, name) in FUNCTIONS {
        let package_word = runtime.ensure_package(ctx, package)?;
        Package::from_word(package_word).intern(ctx, runtime, name)?;
        let registered = if package == "COMMON-LISP" && matches!(name, "PRINC" | "PRIN1" | "PRINT")
        {
            register_print_builtin(ctx, runtime, name)
        } else if package == "COMMON-LISP"
            && matches!(
                name,
                "PRINC-TO-STRING" | "PRIN1-TO-STRING" | "WRITE-TO-STRING"
            )
        {
            crate::to_string::register(ctx, runtime, name)
        } else if name == "PRINT-NOT-READABLE-OBJECT" {
            crate::opaque::register_print_not_readable_object(ctx, runtime)
        } else if name == "PRINT-OBJECT" {
            let identifier = BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("PRINT-OBJECT"),
            );
            let lambda_list = LambdaList::fixed(&[OBJECT_PARAMETER, STREAM_PARAMETER]);
            register_adapted(ctx, runtime, identifier, lambda_list, print_object_default)
        } else if name == "OBJECT-IDENTITY" {
            crate::opaque::register_object_identity(ctx, runtime)
        } else if let Some((identifier, lambda_list, function)) = pretty_builtin(package, name) {
            register_adapted(ctx, runtime, identifier, lambda_list, function)
        } else {
            runtime.define_function(ctx, package, name, Word::UNBOUND) // check-added-lines: allow(unbound) placeholder for unimplemented printer surface
        };
        registered?;
    }
    for (package, name) in VARIABLES {
        let package = runtime.ensure_package(ctx, package)?;
        let (mut symbol, _status) = Package::from_word(package).intern(ctx, runtime, name)?;
        let token = push_root(ctx, &mut symbol);
        let result = initialise_variable(ctx, runtime, name, symbol);
        let _ = pop_root(ctx, token);
        result?;
    }
    Ok(())
}

fn register_print_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::with_optional(&[OBJECT_PARAMETER], &[STREAM_PARAMETER]),
        convention: BuiltinConvention::Adapted,
    };
    let (identifier, function): (BuiltinIdentifier, ncl_object::RustBuiltin) = if name == "PRINC" {
        (
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("PRINC")),
            princ,
        )
    } else if name == "PRIN1" {
        (
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("PRIN1")),
            prin1,
        )
    } else if name == "PRINT" {
        (
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("PRINT")),
            print,
        )
    } else {
        return Err(ObjectError::Layout);
    };
    runtime.register_builtin(
        ctx,
        identifier,
        BuiltinImplementation::adapted(descriptor, function, print_arguments),
    )?;
    Ok(())
}

fn print_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len())
        .map(|index| args.get(index).ok_or(ObjectError::TypeError))
        .collect()
}

fn princ(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let options = PrintOptions::from_specials(ctx, runtime)
        .with_escape(false)
        .with_readably(false);
    print_object(ctx, runtime, args, options)
}

fn prin1(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let options = PrintOptions::from_specials(ctx, runtime).with_escape(true);
    print_object(ctx, runtime, args, options)
}

fn print(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = output_stream(ctx, runtime, args.get(1))?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let options = PrintOptions::from_specials(ctx, runtime).with_escape(true);
    write_character(ctx, runtime, stream.get(), '\n')?;
    let object = print_object(ctx, runtime, args, options)?;
    let object = HeapRootedWord::new(ctx, object)?;
    write_character(ctx, runtime, stream.get(), ' ')?;
    Ok(object.get())
}

fn print_object(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    options: PrintOptions,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let stream = output_stream(ctx, runtime, args.get(1))?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    emit(ctx, runtime, object.get(), stream.get(), options)?;
    Ok(object.get())
}

pub fn write_character(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Word,
    character: char,
) -> Result<(), ObjectError> {
    call_builtin(
        ctx,
        runtime,
        "WRITE-CHAR",
        &[Word::character(u32::from(character)), stream],
    )?;
    Ok(())
}

/// Write `object` to `stream`: through its structure print function, its
/// `PRINT-OBJECT` method, or the pretty dispatch table, else as printer text.
///
/// The dispatch table is consulted for `object` itself, not for its parts.
pub fn emit(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    stream: Word,
    options: PrintOptions,
) -> Result<(), ObjectError> {
    let object = HeapRootedWord::new(ctx, object)?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let _independent = IndependentOutput::enter(Some(stream.get()));
    let flag = |value: bool| if value { Word::TRUE } else { Word::NIL };
    let bindings = [
        ("*PRINT-ESCAPE*", flag(options.escape())),
        ("*PRINT-READABLY*", flag(options.readably())),
    ];
    with_specials(ctx, runtime, &bindings, |ctx| {
        emit_bound(ctx, runtime, &object, &stream, options)
    })
}

fn emit_bound(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: &HeapRootedWord,
    stream: &HeapRootedWord,
    options: PrintOptions,
) -> Result<(), ObjectError> {
    if options.pretty() {
        let function = current_dispatch(ctx, runtime, object.get())?;
        if function != Word::NIL {
            let function = HeapRootedWord::new(ctx, function)?;
            return with_specials(ctx, runtime, &[("*PRINT-PRETTY*", Word::TRUE)], |ctx| {
                funcall(ctx, runtime, function.get(), &[stream.get(), object.get()]).map(drop)
            });
        }
    }
    print_without_dispatch(ctx, runtime, object, stream, options)
}

/// Write `object` as `PRINT-OBJECT` would, ignoring the dispatch table.
fn print_without_dispatch(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: &HeapRootedWord,
    stream: &HeapRootedWord,
    options: PrintOptions,
) -> Result<(), ObjectError> {
    if matches!(classify_object(ctx, object.get()), ObjectRef::Structure(_))
        && (invoke_structure_print_function(ctx, runtime, object.get(), stream.get())?
            || invoke_print_object_method(ctx, runtime, object.get(), stream.get())?)
    {
        return Ok(());
    }
    write_rendered(ctx, runtime, object, stream, options)
}

/// `(PRINT-OBJECT object stream)` without user-defined methods.
fn print_object_default(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = HeapRootedWord::new(ctx, args.required(0)?)?;
    let stream = HeapRootedWord::new(ctx, args.required(1)?)?;
    if !matches!(classify_object(ctx, object.get()), ObjectRef::Structure(_))
        || !invoke_structure_print_function(ctx, runtime, object.get(), stream.get())?
    {
        let options = PrintOptions::from_specials(ctx, runtime);
        write_rendered(ctx, runtime, &object, &stream, options)?;
    }
    Ok(object.get())
}

fn write_rendered(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: &HeapRootedWord,
    stream: &HeapRootedWord,
    options: PrintOptions,
) -> Result<(), ObjectError> {
    let rendered = write_to_string(ctx, runtime, object.get(), &options)
        .map_err(|error| builtin_error(ctx, runtime, &error))?;
    let rendered = HeapRootedWord::new(ctx, rendered)?;
    call_builtin(
        ctx,
        runtime,
        "WRITE-STRING",
        &[rendered.get(), stream.get()],
    )?;
    Ok(())
}

/// `(%PPRINT-DEFAULT stream object)`, the function `PPRINT-DISPATCH` returns
/// for an object no entry matches.
pub fn default_dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let stream = output_stream(ctx, runtime, Some(args.required(0)?))?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let object = HeapRootedWord::new(ctx, args.required(1)?)?;
    let options = PrintOptions::from_specials(ctx, runtime);
    print_without_dispatch(ctx, runtime, &object, &stream, options)?;
    Ok(Word::NIL)
}

pub fn funcall(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: Word,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = FunctionDesignator::try_from_word(ctx, function)?;
    BuiltinFunctionCaller.call_function(
        ctx,
        runtime,
        function,
        FunctionArguments::new(args),
        &mut MultipleValues::new(),
    )
}

pub fn intern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, package)?;
    let package = HeapRootedWord::new(ctx, package)?;
    let (symbol, _) = Package::from_word(package.get()).intern(ctx, runtime, name)?;
    Ok(symbol)
}

pub fn variable_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let symbol = intern(ctx, runtime, "COMMON-LISP", name)?;
    symbol_value(ctx, symbol)
}

/// Run `body` with each `COMMON-LISP` variable of `bindings` set to its value,
/// restoring the previous values afterwards.
pub fn with_specials<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    bindings: &[(&str, Word)],
    body: impl FnOnce(&mut ThreadContext) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let mut saved = Vec::with_capacity(bindings.len());
    let values = bindings.iter().map(|(_, value)| *value).collect::<Vec<_>>();
    let values = HeapRootedWords::new(ctx, &values)?;
    for ((name, _), value) in bindings.iter().zip(values.iter()) {
        let symbol = intern(ctx, runtime, "COMMON-LISP", name)?;
        let symbol = HeapRootedWord::new(ctx, symbol)?;
        let previous = HeapRootedWord::new(ctx, symbol_value(ctx, symbol.get())?)?;
        set_symbol_value(ctx, symbol.get(), value.get())?;
        saved.push((symbol, previous));
    }
    let result = body(ctx);
    for (symbol, previous) in saved.iter().rev() {
        set_symbol_value(ctx, symbol.get(), previous.get())?;
    }
    result
}

/// Invoke a user-defined `PRINT-OBJECT` method when the CLOS generic exists.
/// The generic wrapper reports `UndefinedFunction` until its method registry
/// has a primary method; that is the signal to use the built-in structure
/// printer below.
fn invoke_print_object_method(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    stream: Word,
) -> Result<bool, ObjectError> {
    with_roots(ctx, &[object, stream], |ctx, roots| {
        let Some(function_word) = runtime.function(ctx, "COMMON-LISP", "PRINT-OBJECT") else {
            return Ok(false);
        };
        let Ok(function) = FunctionObject::try_from(function_word) else {
            return Ok(false);
        };
        let mut caller = BuiltinFunctionCaller;
        let mut values = MultipleValues::new();
        let designator = FunctionDesignator::Function(function);
        let words = [
            roots.first().ok_or(ObjectError::Layout)?.get(),
            roots.get(1).ok_or(ObjectError::Layout)?.get(),
        ];
        match caller.call_function(
            ctx,
            runtime,
            designator,
            FunctionArguments::new(&words),
            &mut values,
        ) {
            Ok(_) => Ok(true),
            Err(ObjectError::UndefinedFunction) => Ok(false),
            Err(error) => Err(error),
        }
    })
}

pub fn output_stream(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    supplied: Option<Word>,
) -> Result<Word, ObjectError> {
    if supplied == Some(Word::TRUE) {
        return variable_value(ctx, runtime, "*TERMINAL-IO*");
    }
    if let Some(stream) = supplied.filter(|stream| *stream != Word::NIL) {
        return Ok(stream);
    }
    variable_value(ctx, runtime, "*STANDARD-OUTPUT*")
}

fn builtin_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<FunctionObject, ObjectError> {
    let word = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    FunctionObject::try_from(word).map_err(|_| ObjectError::UndefinedFunction)
}

pub fn call_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = builtin_function(ctx, runtime, name)?;
    runtime.call_builtin(ctx, function, args)
}

/// Mark one owned variable special and give it its initial value.
fn initialise_variable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    symbol: Word,
) -> Result<(), ObjectError> {
    set_symbol_special(ctx, symbol, true)?;
    let value = if name == "*PRINT-PPRINT-DISPATCH*" {
        default_table(ctx, runtime)?
    } else {
        Word::NIL
    };
    set_symbol_value(ctx, symbol, value)
}
