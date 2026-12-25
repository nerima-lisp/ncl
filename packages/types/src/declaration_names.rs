//! Names of declarations, which cannot also be names of types.

use ncl_object::{
    HeapRootedWord, HeapRootedWords, LispError, ObjectError, ObjectRef, Package, Runtime,
    ThreadContext, Word, classify_object, make_cons, make_string, set_symbol_plist,
    simple_vector_length, simple_vector_ref, string_length, string_ref, symbol_name, symbol_plist,
};

use crate::NamedType;
use crate::deftype::find_property;

/// Whether `(proclaim '(declaration symbol))` made `symbol` a declaration name.
///
/// # Errors
///
/// Returns an object-layer error when the marker cannot be interned or the
/// property list of `symbol` is malformed.
pub fn is_declaration_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: Word,
) -> Result<bool, ObjectError> {
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    has_property(ctx, runtime, &symbol, "DECLARATION-NAME")
}

/// Whether `symbol` names a standard type, a derived type, or a class.
///
/// # Errors
///
/// Returns an object-layer error when a marker cannot be interned or the
/// property list of `symbol` is malformed.
pub fn names_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: Word,
) -> Result<bool, ObjectError> {
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    if has_property(ctx, runtime, &symbol, "DEFTYPE-EXPANDER")? {
        return Ok(true);
    }
    let name = symbol_text(ctx, symbol.get())?;
    let qualified = runtime.structure_class_name(ctx, symbol.get())?;
    if registered_class(ctx, runtime, &qualified).is_some() {
        return Ok(true);
    }
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let standard = Package::from_word(package)
        .find_symbol_by_name(ctx, &name)?
        .map(|(standard, _)| standard);
    if standard == Some(symbol.get()) && is_standard_type(&name) {
        return Ok(true);
    }
    let Some(class) = registered_class(ctx, runtime, &name) else {
        return Ok(false);
    };
    let class_name = simple_vector_ref(ctx, class, 0)?;
    if is_symbol(ctx, class_name) {
        return Ok(class_name == symbol.get());
    }
    // A class named by a string belongs to the standard symbol if there is one.
    Ok(standard.is_none_or(|standard| standard == symbol.get()))
}

/// Record `symbols` as declaration names, or none of them on an error.
///
/// # Errors
///
/// Signals an error when one of `symbols` names a type, and returns an
/// object-layer error when one is not a symbol or storage is exhausted.
pub fn proclaim_declaration_names(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbols: &[Word],
) -> Result<(), ObjectError> {
    let symbols = HeapRootedWords::new(ctx, symbols)?;
    for symbol in symbols.iter() {
        if names_type(ctx, runtime, symbol.get())? {
            return Err(name_conflict(
                ctx,
                runtime,
                symbol,
                "~S names a type and cannot name a declaration",
            ));
        }
    }
    for symbol in symbols.iter() {
        record_declaration_name(ctx, runtime, symbol)?;
    }
    Ok(())
}

fn record_declaration_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: &HeapRootedWord,
) -> Result<(), ObjectError> {
    if is_declaration_name(ctx, runtime, symbol.get())? {
        return Ok(());
    }
    let property = marker(ctx, runtime, "DECLARATION-NAME")?;
    let property = HeapRootedWord::new(ctx, property)?;
    let plist = symbol_plist(ctx, symbol.get())?;
    let entry = make_cons(ctx, runtime, Word::TRUE, plist)?;
    let entry = make_cons(ctx, runtime, property.get(), entry)?;
    set_symbol_plist(ctx, symbol.get(), entry)
}

/// Reject the definition of a type whose name is a declaration name.
///
/// # Errors
///
/// Signals an error when `symbol` is a declaration name.
pub fn check_type_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: Word,
) -> Result<(), ObjectError> {
    let symbol = HeapRootedWord::new(ctx, symbol)?;
    if is_declaration_name(ctx, runtime, symbol.get())? {
        return Err(name_conflict(
            ctx,
            runtime,
            &symbol,
            "~S names a declaration and cannot name a type",
        ));
    }
    Ok(())
}

/// Whether the standard symbol `name` is a type by itself.
///
/// `VALUES` is not: it only starts a compound type specifier.
fn is_standard_type(name: &str) -> bool {
    name != "VALUES"
        && (NamedType::from_name(name).is_some()
            || matches!(name, "SIGNED-BYTE" | "UNSIGNED-BYTE" | "BIT"))
}

fn is_symbol(ctx: &ThreadContext, word: Word) -> bool {
    matches!(classify_object(ctx, word), ObjectRef::Symbol(_))
}

/// The class descriptor registered under `key`, ignoring removed names.
fn registered_class(ctx: &mut ThreadContext, runtime: &Runtime, key: &str) -> Option<Word> {
    let class = runtime.class(ctx, key)?;
    (matches!(classify_object(ctx, class), ObjectRef::SimpleVector(_))
        && simple_vector_length(ctx, class).is_ok_and(|length| length > 0))
    .then_some(class)
}

fn has_property(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: &HeapRootedWord,
    name: &str,
) -> Result<bool, ObjectError> {
    let property = marker(ctx, runtime, name)?;
    Ok(find_property(ctx, symbol.get(), property)?.is_some())
}

fn marker(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "NCL")?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    Ok(symbol)
}

fn symbol_text(ctx: &ThreadContext, symbol: Word) -> Result<String, ObjectError> {
    let name = symbol_name(ctx, symbol)?;
    (0..string_length(ctx, name)?)
        .map(|index| string_ref(ctx, name, index))
        .collect()
}

fn name_conflict(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: &HeapRootedWord,
    message: &str,
) -> ObjectError {
    let condition = make_cons(ctx, runtime, symbol.get(), Word::NIL)
        .and_then(|arguments| HeapRootedWord::new(ctx, arguments))
        .and_then(|arguments| {
            let characters = message.chars().collect::<Vec<_>>();
            let format_control = make_string(ctx, runtime, &characters)?;
            Ok(LispError::SimpleError {
                format_control,
                format_arguments: arguments.get(),
            })
        });
    match condition {
        Ok(condition) => {
            ctx.set_pending_lisp_error(condition);
            ObjectError::TypeError
        }
        Err(error) => error,
    }
}
