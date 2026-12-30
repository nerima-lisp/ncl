//! Walking lists that Lisp code supplies.

use ncl_object::{ObjectError, ThreadContext, Word, car, cdr, cons::CdrCycle};

/// The elements of the proper list `list`, read without allocating, so that the
/// whole list is validated before a caller acts on any element.
///
/// # Errors
/// Returns a type error when `list` is circular or does not end in `NIL`.
pub fn proper_list(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut elements = Vec::new();
    let mut cycle = CdrCycle::new(list);
    while list != Word::NIL {
        elements.push(car(ctx, list)?);
        list = cdr(ctx, list)?;
        if cycle.advance(list) {
            return Err(ObjectError::TypeError);
        }
    }
    Ok(elements)
}
