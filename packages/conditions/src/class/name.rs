//! The name field of a class descriptor.

use ncl_object::{
    ObjectError, ObjectRef, ThreadContext, Word, classify_object, simple_vector_length,
    simple_vector_ref, symbol_name,
};

use super::NAME_SLOT;

/// Index of `CLASS-NAME` in an `ncl-clos` descriptor. Condition descriptors are
/// too short to have it.
const CLOS_NAME_SLOT: usize = 5;

/// The name string of a condition class. An `ncl-clos` descriptor is not a
/// condition class, and its name field is returned as it is.
///
/// # Errors
/// Returns an object-layer error when `class` is not a descriptor vector.
pub fn class_name_string(ctx: &ThreadContext, class: Word) -> Result<Word, ObjectError> {
    let is_condition_class = simple_vector_length(ctx, class)? <= CLOS_NAME_SLOT;
    let name = simple_vector_ref(ctx, class, NAME_SLOT)?;
    if is_condition_class && matches!(classify_object(ctx, name), ObjectRef::Symbol(_)) {
        symbol_name(ctx, name)
    } else {
        Ok(name)
    }
}
