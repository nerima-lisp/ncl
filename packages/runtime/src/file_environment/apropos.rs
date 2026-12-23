//! `APROPOS` and `APROPOS-LIST`.

use std::collections::HashSet;

use ncl_compiler_front::form::word_string;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues, ObjectError,
    ObjectRef, Package, Parameter, ParameterType, Runtime as ObjectRuntime, RustBuiltin,
    ThreadContext, Word, car, cdr, classify_object, make_cons, symbol_name, with_rooted_slice,
};

use super::signal::{TypeAtom, string_designator, type_error};
use crate::Runtime;

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const STRING: &[Parameter] = &[parameter("STRING-DESIGNATOR")];
const PACKAGE: &[Parameter] = &[parameter("PACKAGE-DESIGNATOR")];

pub(super) fn register(ctx: &mut ThreadContext, object: &ObjectRuntime) -> Result<(), ObjectError> {
    let descriptor = Builtin {
        lambda_list: LambdaList::with_optional(STRING, PACKAGE),
        convention: BuiltinConvention::Adapted,
    };
    for (name, function) in [
        ("APROPOS-LIST", apropos_list as RustBuiltin),
        ("APROPOS", apropos),
    ] {
        let implementation = BuiltinImplementation::adapted(descriptor, function, |args| {
            Ok(args.as_slice().to_vec())
        });
        object.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            if name == "APROPOS" {
                // Printing a symbol re-enters the evaluator.
                implementation.with_nested_evaluation()
            } else {
                implementation
            },
        )?;
    }
    Ok(())
}

/// `None` or `NIL` search every package.
fn package_argument(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    argument: Option<Word>,
) -> Result<Option<Package>, ObjectError> {
    let Some(designator) = argument.filter(|word| *word != Word::NIL) else {
        return Ok(None);
    };
    if matches!(classify_object(ctx, designator), ObjectRef::Package(_)) {
        return Ok(Some(Package::from_word(designator)));
    }
    let name = string_designator(ctx, object, designator)?;
    object.find_package(ctx, &name).map_or_else(
        || {
            Err(type_error(
                ctx,
                object,
                designator,
                &[TypeAtom::Symbol("AND"), TypeAtom::Symbol("PACKAGE")],
            ))
        },
        |package| Ok(Some(Package::from_word(package))),
    )
}

/// The symbols accessible in `package`, or in every package, as `DO-SYMBOLS` sees them.
fn candidate_symbols(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    package: Option<Package>,
) -> Result<Word, ObjectError> {
    let package = HeapRootedWord::new(ctx, package.map_or(Word::NIL, Package::as_word))?;
    let keyword_package = object
        .find_package(ctx, "KEYWORD")
        .ok_or(ObjectError::Layout)?;
    let mode = if package.get() == Word::NIL {
        "ALL"
    } else {
        "SYMBOLS"
    };
    let (mode, _) = Package::from_word(keyword_package).intern(ctx, object, mode)?;
    let mode = HeapRootedWord::new(ctx, mode)?;
    let function = object
        .function(ctx, "NCL-EXT", "%PACKAGE-ITERATION-SYMBOLS")
        .ok_or(ObjectError::UndefinedFunction)?;
    object.call_builtin(
        ctx,
        FunctionObject::try_from(function)?,
        &[mode.get(), package.get()],
    )
}

fn fold_case(text: &str) -> String {
    text.chars().flat_map(char::to_uppercase).collect()
}

/// The list of symbols whose names contain the first argument, ignoring case.
fn matching_symbols(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
) -> Result<Word, ObjectError> {
    let needle = fold_case(&string_designator(ctx, object, args.required(0)?)?);
    let package = package_argument(ctx, object, args.get(1))?;
    let mut cursor = candidate_symbols(ctx, object, package)?;
    let mut seen = HashSet::new();
    let mut matches = Vec::new();
    // Nothing below allocates Lisp objects until the matches are rooted.
    while cursor != Word::NIL {
        let symbol = car(ctx, cursor)?;
        let name = symbol_name(ctx, symbol)?;
        let name = word_string(ctx, name).map_err(|_| ObjectError::TypeError)?;
        if fold_case(&name).contains(&needle) && seen.insert(symbol.bits()) {
            matches.push(symbol);
        }
        cursor = cdr(ctx, cursor)?;
    }
    let list_index = matches.len();
    matches.push(Word::NIL);
    with_rooted_slice(ctx, &matches, |ctx, roots| {
        for index in (0..list_index).rev() {
            let symbol = roots.get(index).ok_or(ObjectError::Layout)?.get();
            let tail = roots.get(list_index).ok_or(ObjectError::Layout)?.get();
            let list = make_cons(ctx, object, symbol, tail)?;
            roots.get(list_index).ok_or(ObjectError::Layout)?.set(list);
        }
        roots
            .get(list_index)
            .map(std::cell::Cell::get)
            .ok_or(ObjectError::Layout)
    })
}

fn apropos_list(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let list = matching_symbols(ctx, object, args)?;
    values.set(&[list]);
    Ok(list)
}

fn apropos(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let Some(pointer) = ctx.evaluator_runtime() else {
        return Err(ObjectError::Layout);
    };
    let list = matching_symbols(ctx, object, args)?;
    let cursor = HeapRootedWord::new(ctx, list)?;
    while cursor.get() != Word::NIL {
        let symbol = car(ctx, cursor.get())?;
        ncl_sys::with_opaque_mut(pointer, |runtime: &mut Runtime| {
            crate::load::print_loaded_value(runtime, symbol).map_err(|error| {
                crate::native_error::runtime_error_to_object_error(ctx, object, error, None)
            })
        })?;
        cursor.set(cdr(ctx, cursor.get())?);
    }
    values.set(&[]);
    Ok(Word::NIL)
}
