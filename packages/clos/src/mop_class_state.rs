/// Class descriptor field containing the kind of the class.
pub const CLASS_KIND: usize = 3;
/// The kind of a class that DEFCLASS named as a superclass before its
/// definition.
pub const FORWARD_REFERENCED_KIND: Word = Word::fixnum(2);

/// Whether `class` and all its superclasses are defined.
///
/// # Errors
/// Returns an object error when a descriptor is malformed.
pub fn class_is_finalized(ctx: &ThreadContext, class: Word) -> Result<bool, ObjectError> {
    if simple_vector_length(ctx, class)? > CLASS_KIND
        && class_field(ctx, class, CLASS_KIND)? == FORWARD_REFERENCED_KIND
    {
        return Ok(false);
    }
    for parent in direct_superclasses(ctx, class)? {
        if !class_is_finalized(ctx, parent)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether MAKE-INSTANCE makes instances of `class`.
///
/// It does for a finalized standard class, a condition class, or a descriptor
/// that a Rust caller made without a symbol or string for a name. The other
/// built-in classes and the structure classes have constructors of their own.
///
/// # Errors
/// Returns an object error when a descriptor is malformed.
pub fn class_is_instantiable(ctx: &ThreadContext, class: Word) -> Result<bool, ObjectError> {
    if simple_vector_length(ctx, class)? <= CLASS_EFFECTIVE_SLOTS {
        return Ok(true);
    }
    if class_field(ctx, class, CLASS_KIND)? == Word::NIL {
        return class_is_finalized(ctx, class);
    }
    let name = class_field(ctx, class, CLASS_NAME)?;
    Ok(name == Word::NIL
        || !matches!(
            classify_object(ctx, name),
            ObjectRef::Symbol(_) | ObjectRef::String(_)
        ))
}
