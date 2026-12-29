//! Common Lisp package introspection and mutation builtins.

#[path = "package_management.rs"]
mod package_management;

mod correctable_error;
mod designators;
mod name_conflicts;
mod package_iterator;
mod register;
mod symbol_operations;
use designators::{find_designated_package, load_designated_packages};
pub use designators::{package_designator, string_designator_text, string_designator_word};
pub use register::register;

mod intern_symbol;
use intern_symbol::{intern, status_word};

use crate::argument_errors::type_error;
use ncl_object::{
    BuiltinArgs, BuiltinName, HeapRootedWord, MultipleValues, ObjectError, ObjectRef, ObjectType,
    Package, Parameter, ParameterType, Runtime, ThreadContext, Word, classify_object, symbol_name,
};
use ncl_packages::{PackageListOperations, PackageOperations};
use std::collections::HashSet;

fn with_rooted_words<T>(
    ctx: &mut ThreadContext,
    words: &mut [Word],
    f: impl FnOnce(&mut ThreadContext, &mut [Word]) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let tokens = words
        .iter_mut()
        .map(|word| ncl_object::push_root(ctx, word))
        .collect::<Vec<_>>();
    let result = f(ctx, words);
    let mut cleanup_error = None;
    for token in tokens.into_iter().rev() {
        if !ncl_object::pop_root(ctx, token) {
            cleanup_error = Some(ObjectError::Layout);
        }
    }
    match (result, cleanup_error) {
        (Err(error), _) | (Ok(_), Some(error)) => Err(error),
        (Ok(value), None) => Ok(value),
    }
}

const OBJECT: Parameter = Parameter {
    name: BuiltinName::new("OBJECT"),
    ty: ParameterType::Any,
};
const PACKAGE: Parameter = Parameter {
    name: BuiltinName::new("PACKAGE"),
    ty: ParameterType::PackageDesignator,
};
const NAME: Parameter = Parameter {
    name: BuiltinName::new("NAME"),
    ty: ParameterType::StringDesignator,
};
const FIND_PACKAGE_NAME: Parameter = Parameter {
    name: BuiltinName::new("NAME"),
    ty: ParameterType::Any,
};
const SYMBOLS: Parameter = Parameter {
    name: BuiltinName::new("SYMBOLS"),
    ty: ParameterType::List,
};
const ONE_PACKAGE: &[Parameter] = &[PACKAGE];
const ONE_OBJECT: &[Parameter] = &[OBJECT];
const ONE_NAME: &[Parameter] = &[NAME];
const ONE_FIND_PACKAGE_NAME: &[Parameter] = &[FIND_PACKAGE_NAME];
const ONE_SYMBOLS: &[Parameter] = &[SYMBOLS];
fn package_arg_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    index: usize,
) -> Result<Word, ObjectError> {
    if let Some(word) = args.get(index) {
        return Ok(word);
    }
    let common = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let current_package = Package::from_word(common)
        .intern(ctx, runtime, "*PACKAGE*")?
        .0;
    ncl_object::symbol_value(ctx, current_package)
}

pub fn package_arg(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    index: usize,
) -> Result<Package, ObjectError> {
    let word = package_arg_word(ctx, runtime, args, index)?;
    package_designator(ctx, runtime, word)
}

/// Make the symbols of the package argument at `index` exist before a builtin uses them.
///
/// This can collect, so a builtin calls it before it copies an argument.
fn load_package_arg(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    index: usize,
) -> Result<(), ObjectError> {
    if !runtime.gray_protocol_unloaded() {
        return Ok(());
    }
    let word = package_arg_word(ctx, runtime, args, index)?;
    load_designated_packages(ctx, runtime, &[word])
}

pub fn list_items(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    while list != Word::NIL {
        if !visited.insert(list.bits()) {
            return Err(ObjectError::TypeError);
        }
        result.push(ncl_object::car(ctx, list)?);
        list = ncl_object::cdr(ctx, list)?;
    }
    Ok(result)
}

fn find_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let argument = args.required(0)?;
    if matches!(classify_object(ctx, argument), ObjectRef::Package(_)) {
        return Ok(argument);
    }
    let name = string_designator_text(ctx, argument)?;
    Ok(runtime.find_package(ctx, &name).unwrap_or(Word::NIL))
}

fn package_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    package_arg(ctx, runtime, args, 0)?.name(ctx)
}

fn package_nicknames(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    package_arg(ctx, runtime, args, 0)?.nicknames(ctx)
}

fn package_shadowing_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    package_arg(ctx, runtime, args, 0)?.shadowing_symbols(ctx)
}

fn package_use_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    package_arg(ctx, runtime, args, 0)?.use_list(ctx)
}

fn package_used_by_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    package_arg(ctx, runtime, args, 0)?.used_by_list(ctx)
}

fn list_all_packages(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut packages = runtime.all_packages(ctx)?;
    with_rooted_words(ctx, &mut packages, |ctx, packages| {
        let mut list = [Word::NIL];
        with_rooted_words(ctx, &mut list, |ctx, list| {
            for package in packages.iter().rev().copied() {
                list[0] = ncl_object::make_cons(ctx, runtime, package, list[0])?;
            }
            Ok(list[0])
        })
    })
}

fn find_all_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = string_designator_text(ctx, args.required(0)?)?
        .chars()
        .collect::<Vec<_>>();
    let name_length = name.len();
    runtime.load_gray_protocol(ctx)?;
    let mut candidates = Vec::new();
    for package in runtime.all_packages(ctx)? {
        Package::from_word(package).for_each_symbol(ctx, |symbol| candidates.push(symbol))?;
    }
    let mut symbols = Vec::new();
    with_rooted_words(ctx, &mut candidates, |ctx, candidates| {
        let mut seen = HashSet::new();
        for symbol in candidates.iter().copied() {
            if seen.contains(&symbol) {
                continue;
            }
            let symbol_name = symbol_name(ctx, symbol)?;
            if ncl_object::string_length(ctx, symbol_name)? == name_length
                && name.iter().copied().enumerate().all(|(index, character)| {
                    ncl_object::string_ref(ctx, symbol_name, index) == Ok(character)
                })
            {
                seen.insert(symbol);
                symbols.push(symbol);
            }
        }
        Ok(())
    })?;
    with_rooted_words(ctx, &mut symbols, |ctx, symbols| {
        let mut list = [Word::NIL];
        with_rooted_words(ctx, &mut list, |ctx, list| {
            for symbol in symbols.iter().rev().copied() {
                list[0] = ncl_object::make_cons(ctx, runtime, symbol, list[0])?;
            }
            Ok(list[0])
        })
    })
}

fn package_error_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    ncl_conditions::read_builtin_slot(ctx, runtime, args.required(0)?, "PACKAGE-ERROR", "PACKAGE")
}

fn packagep(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(
        if matches!(
            classify_object(ctx, args.required(0)?),
            ObjectRef::Package(_)
        ) {
            Word::TRUE
        } else {
            Word::NIL
        },
    )
}

fn find_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    load_package_arg(ctx, runtime, args, 1)?;
    let name = string_designator_text(ctx, args.required(0)?)?;
    let package = package_arg(ctx, runtime, args, 1)?;
    let found = package.find_symbol_by_name(ctx, &name)?;
    let Some((symbol, status)) = found else {
        values.set(&[Word::NIL, Word::NIL]);
        return Ok(Word::NIL);
    };
    let mut symbol = symbol;
    let status = with_rooted_words(ctx, std::slice::from_mut(&mut symbol), |ctx, _| {
        status_word(ctx, runtime, status)
    })?;
    values.set(&[symbol, status]);
    Ok(symbol)
}

/// Change the standing in a package of one symbol: the package comes before the symbol.
type SymbolOperation = fn(&mut ThreadContext, &Runtime, Word, Word) -> Result<(), ObjectError>;

fn mutate_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    operation: SymbolOperation,
) -> Result<Word, ObjectError> {
    load_package_arg(ctx, runtime, args, 1)?;
    let mut symbols = designated_list(ctx, args.required(0)?)?;
    with_rooted_words(ctx, &mut symbols, |ctx, symbols| {
        let mut package = package_arg(ctx, runtime, args, 1)?.as_word();
        with_rooted_words(ctx, std::slice::from_mut(&mut package), |ctx, package| {
            for symbol in symbols.iter().copied() {
                if !matches!(classify_object(ctx, symbol), ObjectRef::Symbol(_)) {
                    return Err(type_error(ctx, symbol, ObjectType::Symbol));
                }
                let package = package.first().copied().ok_or(ObjectError::Layout)?;
                operation(ctx, runtime, package, symbol)?;
            }
            Ok(Word::TRUE)
        })
    })
}

fn export(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    mutate_symbols(ctx, runtime, args, symbol_operations::export_symbol)
}

fn unexport(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    mutate_symbols(ctx, runtime, args, symbol_operations::unexport_symbol)
}

fn unintern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    load_package_arg(ctx, runtime, args, 1)?;
    let name = string_designator_text(ctx, args.required(0)?)?;
    let package = package_arg(ctx, runtime, args, 1)?;
    let designator = args.required(0)?;
    if matches!(classify_object(ctx, designator), ObjectRef::Symbol(_))
        && !symbol_operations::is_accessible(ctx, package.as_word(), designator)?
    {
        return Ok(Word::NIL);
    }
    let removed = name_conflicts::unintern(ctx, runtime, package.as_word(), &name)?;
    Ok(if removed { Word::TRUE } else { Word::NIL })
}

fn import(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    mutate_symbols(ctx, runtime, args, symbol_operations::import_symbol)
}

fn shadowing_import(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    mutate_symbols(ctx, runtime, args, |ctx, runtime, package, symbol| {
        Package::from_word(package).shadowing_import(ctx, runtime, symbol)
    })
}

fn shadow(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    load_package_arg(ctx, runtime, args, 1)?;
    let mut names = designated_list(ctx, args.required(0)?)?;
    with_rooted_words(ctx, &mut names, |ctx, names| {
        let mut package = package_arg(ctx, runtime, args, 1)?.as_word();
        with_rooted_words(ctx, std::slice::from_mut(&mut package), |ctx, package| {
            for name in names.iter().copied() {
                let name = string_designator_text(ctx, name)?;
                let name =
                    ncl_object::make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
                Package::from_word(package[0]).shadow(ctx, runtime, name)?;
            }
            Ok(Word::TRUE)
        })
    })
}

fn use_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    load_package_arg(ctx, runtime, args, 1)?;
    let used = designated_list(ctx, args.required(0)?)?;
    let used = designated_packages(ctx, runtime, used)?;
    let package = package_arg(ctx, runtime, args, 1)?;
    name_conflicts::use_packages(ctx, runtime, package.as_word(), &used)?;
    Ok(Word::TRUE)
}

/// The packages that `designators` designate, after loading any that is defined on demand.
fn designated_packages(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut designators: Vec<Word>,
) -> Result<Vec<HeapRootedWord>, ObjectError> {
    with_rooted_words(ctx, &mut designators, |ctx, designators| {
        load_designated_packages(ctx, runtime, designators)?;
        designators
            .iter()
            .map(|designator| {
                let package = package_designator(ctx, runtime, *designator)?;
                HeapRootedWord::new(ctx, package.as_word())
            })
            .collect()
    })
}

fn unuse_package(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut used = package_designator_list(ctx, runtime, args.required(0)?)?;
    with_rooted_words(ctx, &mut used, |ctx, used| {
        let mut package = package_arg(ctx, runtime, args, 1)?.as_word();
        with_rooted_words(ctx, std::slice::from_mut(&mut package), |ctx, package| {
            let mut changed = false;
            for designator in used.iter().copied() {
                let used = package_designator(ctx, runtime, designator)?;
                let package_word = package.first().copied().ok_or(ObjectError::Layout)?;
                changed |= Package::from_word(package_word).unuse_package(ctx, used.as_word())?;
            }
            Ok(if changed { Word::TRUE } else { Word::NIL })
        })
    })
}

/// The elements named by a designator for a list: a list stands for itself and
/// any other object for the list holding only that object.
fn designated_list(ctx: &ThreadContext, word: Word) -> Result<Vec<Word>, ObjectError> {
    if word == Word::NIL || word.is_cons() {
        list_items(ctx, word)
    } else {
        Ok(vec![word])
    }
}

fn package_designator_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Vec<Word>, ObjectError> {
    let designators = designated_list(ctx, word)?;
    for designator in designators.iter().copied() {
        package_designator(ctx, runtime, designator)?;
    }
    Ok(designators)
}

#[cfg(test)]
#[path = "tests/introspection.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/gray_first_use.rs"]
mod gray_first_use_tests;
