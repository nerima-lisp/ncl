use super::{ObjectError, Runtime, Sequence, ThreadContext, Word, scope_rooted_slice};
use core::ops::Range;
use ncl_object::{
    ArrayElementType, List, array_offset, car, cdr, make_cons, object_widetag,
    simple_vector_length, simple_vector_offset, specialized_array_element_type,
    specialized_array_offset, string_length, string_ref, validate_array_element, widetag,
};

/// The header slots of a rank-one array that follow its dimension and fill pointer.
const STORAGE: usize = array_offset::DYNAMIC_BASE + 2;
const STORAGE_INDEX: usize = STORAGE + 1;

/// Read every element of `sequence`.
pub fn sequence_values(ctx: &ThreadContext, sequence: Sequence) -> Result<Vec<Word>, ObjectError> {
    let mut values = Vec::new();
    match sequence {
        Sequence::List(list) => {
            let mut cursor = match list {
                List::Nil => Word::NIL,
                List::Cons(value) => value.into(),
            };
            let mut cycle = ncl_object::cons::CdrCycle::new(cursor);
            while cursor != Word::NIL {
                if !cursor.is_cons() {
                    return Err(ObjectError::TypeError);
                }
                values.push(car(ctx, cursor)?);
                cursor = cdr(ctx, cursor)?;
                if cycle.advance(cursor) {
                    return Err(ObjectError::TypeError);
                }
            }
        }
        Sequence::Vector(vector) => {
            let word: Word = vector.into();
            let length = simple_vector_length(ctx, word)?;
            return simple_values(ctx, word, 0..length);
        }
        Sequence::String(string) => {
            let word: Word = string.into();
            for index in 0..string_length(ctx, word)? {
                values.push(Word::character(u32::from(string_ref(ctx, word, index)?)));
            }
        }
        Sequence::Array { object, .. } => {
            if object_widetag(ctx, object) == Some(widetag::SPECIALIZED_ARRAY) {
                let length = vector_capacity(ctx, object)?;
                return specialized_values(ctx, object, 0..length);
            }
            return header_values(ctx, object)?
                .map_or_else(|| super::super::array_values(ctx, object), Ok);
        }
    }
    Ok(values)
}

fn vector_capacity(ctx: &ThreadContext, array: Word) -> Result<usize, ObjectError> {
    let dimensions = ncl_object::array_dimensions(ctx, array)?;
    if let [capacity] = dimensions.as_slice() {
        Ok(*capacity)
    } else {
        Err(ObjectError::TypeError)
    }
}

/// Read the elements of a vector whose header refers to a simple vector or a
/// specialized array. Return `None` for other storage, whose elements have to be
/// read one at a time.
fn header_values(ctx: &ThreadContext, array: Word) -> Result<Option<Vec<Word>>, ObjectError> {
    let capacity = vector_capacity(ctx, array)?;
    let length = if ncl_arrays::array_has_fill_pointer_p(ctx, array)? {
        ncl_arrays::fill_pointer(ctx, array)?
    } else {
        capacity
    };
    let header = |slot| ncl_object::get(ctx, array, widetag::NON_SIMPLE_ARRAY, slot);
    let storage = header(STORAGE)?;
    let elements = header(STORAGE_INDEX)?
        .as_fixnum()
        .and_then(|first| usize::try_from(first).ok())
        .and_then(|first| Some(first..first.checked_add(length)?))
        .filter(|_| length <= capacity);
    let Some(elements) = elements else {
        return Ok(None);
    };
    match object_widetag(ctx, storage) {
        Some(widetag::SIMPLE_VECTOR) if elements.end <= simple_vector_length(ctx, storage)? => {
            simple_values(ctx, storage, elements).map(Some)
        }
        Some(widetag::SPECIALIZED_ARRAY) if elements.end <= vector_capacity(ctx, storage)? => {
            specialized_values(ctx, storage, elements).map(Some)
        }
        _ => Ok(None), // check-added-lines: allow(wildcard) every other storage is read per element
    }
}

fn simple_values(
    ctx: &ThreadContext,
    vector: Word,
    elements: Range<usize>,
) -> Result<Vec<Word>, ObjectError> {
    let first = simple_vector_offset::DATA;
    let slots = first + elements.start..first + elements.end;
    ctx.read_object_words(vector, widetag::SIMPLE_VECTOR, slots)
}

fn specialized_values(
    ctx: &ThreadContext,
    array: Word,
    elements: Range<usize>,
) -> Result<Vec<Word>, ObjectError> {
    let element_type = specialized_array_element_type(ctx, array)?;
    if element_type == ArrayElementType::Bit {
        if elements.start > elements.end || elements.end > vector_capacity(ctx, array)? {
            return Err(ObjectError::Layout);
        }
        if elements.is_empty() {
            return Ok(Vec::new());
        }
        let width = ArrayElementType::BITS_PER_WORD;
        let first_word = elements.start / width;
        let end_word = elements.end.div_ceil(width);
        let first = specialized_array_offset::DATA;
        let slots = first.checked_add(first_word).ok_or(ObjectError::Layout)?
            ..first.checked_add(end_word).ok_or(ObjectError::Layout)?;
        let words = ctx.read_object_words(array, widetag::SPECIALIZED_ARRAY, slots)?;
        return elements
            .map(|index| {
                let word = words
                    .get(index / width - first_word)
                    .and_then(|word| word.as_fixnum())
                    .ok_or(ObjectError::Layout)?;
                Ok(Word::fixnum(word >> (index % width) & 1))
            })
            .collect();
    }
    let first = specialized_array_offset::DATA;
    let slots = first + elements.start..first + elements.end;
    let values = ctx.read_object_words(array, widetag::SPECIALIZED_ARRAY, slots)?;
    if element_type == ArrayElementType::Nil {
        return Ok(values);
    }
    for value in values.iter().copied() {
        let valid_fixnum = match element_type {
            ArrayElementType::Fixnum | ArrayElementType::Signed => value.is_fixnum(),
            ArrayElementType::Unsigned => value.as_fixnum().is_some_and(|value| value >= 0),
            _ => false, // check-added-lines: allow(wildcard) the shared check decides the rest
        };
        if !valid_fixnum {
            validate_array_element(ctx, element_type, value)?;
        }
    }
    Ok(values)
}

#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "the rooting scope rewrites sequence values if allocation moves them"
)]
pub fn list_from_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    values: &mut [Word], // check-added-lines: allow(index) slice type
) -> Result<Word, ObjectError> {
    scope_rooted_slice(ctx, values, |ctx, rooted_values| {
        let mut result = Word::NIL;
        for value in rooted_values.iter().rev().copied() {
            result = make_cons(ctx, runtime, value, result)?;
        }
        Ok(result)
    })
}

pub fn object_sequence(ctx: &mut ThreadContext, word: Word) -> Result<Sequence, ObjectError> {
    super::super::sequence_argument(ctx, word)
}

#[cfg(test)]
#[path = "selection_values_tests.rs"]
mod tests;
