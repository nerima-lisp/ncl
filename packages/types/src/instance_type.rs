//! `TYPE-OF` for instances.

use ncl_object::{ObjectError, ObjectRef, Package, Runtime, ThreadContext, Word, classify_object};

/// The type of an instance: the symbol that names its class, otherwise the
/// class itself. `None` leaves other objects to `type_of_name`.
///
/// Built-in and condition classes keep their names as strings, so only a name
/// that `COMMON-LISP` holds leads back to a symbol.
pub(crate) fn instance_class_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    if !matches!(classify_object(ctx, object), ObjectRef::Instance(_)) {
        return Ok(None);
    }
    let class = ncl_object::instance_class(ctx, ncl_object::Instance::from_word(object))?;
    // ncl-clos keeps CLASS-NAME in field 5, apart from the defining name.
    let field = if ncl_object::simple_vector_length(ctx, class)? > 5 {
        5
    } else {
        0
    };
    let proper = ncl_object::simple_vector_ref(ctx, class, field)?;
    let named_by_symbol = matches!(classify_object(ctx, proper), ObjectRef::Symbol(_));
    let named_by_string = matches!(classify_object(ctx, proper), ObjectRef::String(_));
    if proper == Word::NIL || !(named_by_symbol || named_by_string) {
        return Ok(Some(class));
    }
    let text = if named_by_symbol {
        ncl_object::symbol_name(ctx, proper)?
    } else {
        proper
    };
    let name = (0..ncl_object::string_length(ctx, text)?)
        .map(|index| ncl_object::string_ref(ctx, text, index))
        .collect::<Result<String, _>>()?;
    if runtime.class(ctx, &name) != Some(class) {
        return Ok(Some(class));
    }
    if named_by_symbol {
        return Ok(Some(proper));
    }
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    let found = Package::from_word(package).find_symbol_by_name(ctx, &name)?;
    Ok(Some(found.map_or(class, |(symbol, _)| symbol)))
}
