//! Setters behind the `setf` places of the array accessors.
//!
//! A `*-SET` builtin takes the accessor's arguments and then the new value. A
//! `(setf accessor)` function takes the new value first, as
//! `(setf (apply #'accessor ...) value)` requires. All of them return the value
//! they stored.

use super::helpers::array_argument;
use super::vector::is_simple_bit_array;
use super::{
    ArrayElementType, BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
    array_element_type, array_row_major_set, array_shape, diagnose_access, row_major_index,
};

fn index_argument(index: Word) -> Result<usize, ObjectError> {
    usize::try_from(index.as_fixnum().ok_or(ObjectError::TypeError)?)
        .map_err(|_| ObjectError::TypeError)
}

fn store_element(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    array: Word,
    subscripts: &[Word],
    value: Word,
) -> Result<Word, ObjectError> {
    let vetted = array_argument(ctx, array)?;
    let shape = array_shape(ctx, vetted)?;
    let index = row_major_index(&shape, subscripts);
    let index = diagnose_access(ctx, runtime, &shape, subscripts, index)?;
    array_row_major_set(ctx, array, index, value)?;
    Ok(value)
}

pub(super) fn store_bit(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    array: Word,
    subscripts: &[Word],
    value: Word,
) -> Result<Word, ObjectError> {
    if array_element_type(ctx, array)? != ArrayElementType::Bit
        || !matches!(value.as_fixnum(), Some(0 | 1))
    {
        return Err(ObjectError::TypeError);
    }
    store_element(ctx, runtime, array, subscripts, value)
}

/// `(NCL-EXT::AREF-SET array subscript... value)`.
pub(super) fn aref_set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [array, subscripts @ .., value] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    store_element(ctx, runtime, *array, subscripts, *value)
}

/// `(NCL-EXT::BIT-SET bit-array subscript... bit)`.
pub(super) fn bit_set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [array, subscripts @ .., value] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    store_bit(ctx, runtime, *array, subscripts, *value)
}

pub(super) fn sbit_set_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [array, subscripts @ .., value] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let array = array_argument(ctx, *array)?;
    if !is_simple_bit_array(ctx, array)? {
        return Err(ObjectError::TypeError);
    }
    store_bit(ctx, runtime, array, subscripts, *value)
}

/// `(NCL-EXT::ROW-MAJOR-AREF-SET array index value)`.
pub(super) fn row_major_aref_set_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let index = index_argument(args.required(1)?)?;
    let value = args.required(2)?;
    array_row_major_set(ctx, args.required(0)?, index, value)?;
    Ok(value)
}

/// `(NCL-EXT::FILL-POINTER-SET vector fill-pointer)`.
pub(super) fn fill_pointer_set_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = args.required(1)?;
    ncl_arrays::set_fill_pointer(ctx, args.required(0)?, index_argument(value)?)?;
    Ok(value)
}

/// `((setf aref) value array subscript...)`.
pub(super) fn setf_aref_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value, array, subscripts @ ..] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    store_element(ctx, runtime, *array, subscripts, *value)
}

/// `((setf bit) bit bit-array subscript...)`.
pub(super) fn setf_bit_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value, array, subscripts @ ..] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    store_bit(ctx, runtime, *array, subscripts, *value)
}

/// `((setf sbit) bit simple-bit-array subscript...)`.
pub(super) fn setf_sbit_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [value, array, subscripts @ ..] = args.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let array = array_argument(ctx, *array)?;
    if !is_simple_bit_array(ctx, array)? {
        return Err(ObjectError::TypeError);
    }
    store_bit(ctx, runtime, array, subscripts, *value)
}
