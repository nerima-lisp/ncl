//! `TYPE-OF` for instances of user-defined classes.

use ncl_object::{ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object};

/// The type of an instance of a DEFCLASS class: its proper name when that
/// names the class, otherwise the class itself. `None` leaves other objects,
/// and classes without a symbol name, to `type_of_name`.
pub(crate) fn instance_class_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    if !matches!(classify_object(ctx, object), ObjectRef::Instance(_)) {
        return Ok(None);
    }
    let class = ncl_object::instance_class(ctx, ncl_object::Instance::from_word(object))?;
    // Condition class descriptors are shorter than DEFCLASS ones.
    if ncl_object::simple_vector_length(ctx, class)? <= 4 {
        return Ok(None);
    }
    // ncl-clos keeps CLASS-NAME in field 5, apart from the defining name.
    let field = if ncl_object::simple_vector_length(ctx, class)? > 5 {
        5
    } else {
        0
    };
    let proper = ncl_object::simple_vector_ref(ctx, class, field)?;
    if proper == Word::NIL {
        return Ok(Some(class));
    }
    if !matches!(classify_object(ctx, proper), ObjectRef::Symbol(_)) {
        return Ok(None);
    }
    let name = ncl_object::symbol_name(ctx, proper)?;
    let name = (0..ncl_object::string_length(ctx, name)?)
        .map(|index| ncl_object::string_ref(ctx, name, index))
        .collect::<Result<String, _>>()?;
    Ok(Some(if runtime.class(ctx, &name) == Some(class) {
        proper
    } else {
        class
    }))
}
