use super::{ObjectError, Runtime, Sequence, ThreadContext, Word, scope_rooted_slice};
use ncl_object::{
    ArrayElementType, List, car, cdr, make_cons, object_widetag, simple_vector_length,
    simple_vector_offset, specialized_array_offset, string_length, string_ref,
    validate_array_element, widetag,
};

/// Read every element of `sequence`.
pub fn sequence_values(ctx: &ThreadContext, sequence: Sequence) -> Result<Vec<Word>, ObjectError> {
    let mut values = Vec::new();
    match sequence {
        Sequence::List(list) => {
            let mut cursor = match list {
                List::Nil => Word::NIL,
                List::Cons(value) => value.into(),
            };
            while cursor != Word::NIL {
                if !cursor.is_cons() {
                    return Err(ObjectError::TypeError);
                }
                values.push(car(ctx, cursor)?);
                cursor = cdr(ctx, cursor)?;
            }
        }
        Sequence::Vector(vector) => {
            let word: Word = vector.into();
            let first = simple_vector_offset::DATA;
            let end = first + simple_vector_length(ctx, word)?;
            return ctx.read_object_words(word, widetag::SIMPLE_VECTOR, first..end);
        }
        Sequence::String(string) => {
            let word: Word = string.into();
            for index in 0..string_length(ctx, word)? {
                values.push(Word::character(u32::from(string_ref(ctx, word, index)?)));
            }
        }
        Sequence::Array {
            object,
            element_type,
        } => {
            return if object_widetag(ctx, object) == Some(widetag::SPECIALIZED_ARRAY) {
                specialized_values(ctx, object, element_type)
            } else {
                super::super::array_values(ctx, object)
            };
        }
    }
    Ok(values)
}

fn specialized_values(
    ctx: &ThreadContext,
    array: Word,
    element_type: ArrayElementType,
) -> Result<Vec<Word>, ObjectError> {
    let length = ncl_object::array_dimensions(ctx, array)?
        .iter()
        .product::<usize>();
    let first = specialized_array_offset::DATA;
    let values = ctx.read_object_words(array, widetag::SPECIALIZED_ARRAY, first..first + length)?;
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
