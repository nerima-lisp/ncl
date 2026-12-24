use super::array_shape;
use ncl_arrays::{
    ArrayElementType, adjustable_array_p, array_displacement, array_element_type,
    array_has_fill_pointer_p,
};
use ncl_object::package::{nil, truth};
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object, make_simple_vector,
};

pub(super) fn vector_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    make_simple_vector(ctx, runtime, args.as_slice())
}

/// Whether `value` is a bit array of any rank that is not adjustable, has no
/// fill pointer, and is not displaced.
pub(super) fn is_simple_bit_array(ctx: &ThreadContext, value: Word) -> Result<bool, ObjectError> {
    Ok(match classify_object(ctx, value) {
        ObjectRef::SpecializedArray(_) => array_element_type(ctx, value)? == ArrayElementType::Bit,
        ObjectRef::Array(_) => {
            array_element_type(ctx, value)? == ArrayElementType::Bit
                && !adjustable_array_p(ctx, value)?
                && !array_has_fill_pointer_p(ctx, value)?
                && array_displacement(ctx, value)?.0 == Word::NIL
        }
        // check-added-lines: allow(wildcard) ObjectRef is non-exhaustive.
        _ => false,
    })
}

pub(super) fn simple_bit_vector_p_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    let simple_bit_vector = is_simple_bit_array(ctx, value)? && array_shape(ctx, value)?.len() == 1;
    Ok(if simple_bit_vector { truth() } else { nil() })
}

pub(super) fn bit_vector_p_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(0)?;
    let bit_vector = array_element_type(ctx, value) == Ok(ArrayElementType::Bit)
        && array_shape(ctx, value).is_ok_and(|shape| shape.len() == 1);
    Ok(if bit_vector { truth() } else { nil() })
}
