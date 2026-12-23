use crate::argument_errors::type_error;
use ncl_object::{
    LispError, ObjectError, ObjectRef, ObjectType, Package, PackageError, Runtime, ThreadContext,
    Word, classify_object, symbol_name,
};

pub fn string_designator_text(ctx: &mut ThreadContext, word: Word) -> Result<String, ObjectError> {
    let object = classify_object(ctx, word);
    if let ObjectRef::String(_) = object {
        let length = ncl_object::string_length(ctx, word)?;
        (0..length)
            .map(|index| ncl_object::string_ref(ctx, word, index))
            .collect()
    } else if let ObjectRef::Symbol(symbol) = object {
        let name = symbol_name(ctx, symbol)?;
        let length = ncl_object::string_length(ctx, name)?;
        (0..length)
            .map(|index| ncl_object::string_ref(ctx, name, index))
            .collect()
    } else if let ObjectRef::Character(character) = object {
        char::from_u32(character)
            .map(|character| character.to_string())
            .ok_or(ObjectError::TypeError)
    } else {
        Err(type_error(ctx, word, ObjectType::String))
    }
}

pub fn string_designator_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Word, ObjectError> {
    let object = classify_object(ctx, word);
    if let ObjectRef::String(_) = object {
        Ok(word)
    } else if let ObjectRef::Symbol(symbol) = object {
        symbol_name(ctx, symbol)
    } else if let ObjectRef::Character(character) = object {
        let character = char::from_u32(character).ok_or(ObjectError::TypeError)?;
        ncl_object::make_string(ctx, runtime, &[character])
    } else {
        Err(type_error(ctx, word, ObjectType::String))
    }
}

/// Whether `word` designates `NCL-GRAY` while its definitions are not evaluated yet.
fn awaits_gray_protocol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<bool, ObjectError> {
    let package = match classify_object(ctx, word) {
        ObjectRef::Package(package) => Some(package),
        ObjectRef::String(_) | ObjectRef::Symbol(_) | ObjectRef::Character(_) => {
            let name = string_designator_text(ctx, word)?;
            runtime.find_package(ctx, &name)
        }
        _ => None, // check-added-lines: allow(wildcard) the builtin reports every other object as no designator
    };
    package.map_or(Ok(false), |package| {
        runtime.awaits_gray_protocol(ctx, Package::from_word(package))
    })
}

/// Evaluate the `NCL-GRAY` definitions if one of `designators` names that package and they are
/// still missing.
///
/// The evaluation can collect, so a builtin calls this before it copies an argument.
pub fn load_designated_packages(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    designators: &[Word],
) -> Result<(), ObjectError> {
    if !runtime.gray_protocol_unloaded() {
        return Ok(());
    }
    for designator in designators.iter().copied() {
        if awaits_gray_protocol(ctx, runtime, designator)? {
            return runtime.load_gray_protocol(ctx);
        }
    }
    Ok(())
}

pub fn package_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
) -> Result<Package, ObjectError> {
    if let ObjectRef::Package(package) = classify_object(ctx, word) {
        return Ok(Package::from_word(package));
    }
    let name = string_designator_text(ctx, word)?;
    if let Some(package) = runtime.find_package(ctx, &name) {
        return Ok(Package::from_word(package));
    }
    ctx.set_pending_lisp_error(LispError::PackageError(PackageError::NotFound));
    Err(ObjectError::TypeError)
}
