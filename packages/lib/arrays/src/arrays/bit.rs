use super::helpers::array_argument;
use super::setters::store_bit;
use super::vector::is_simple_bit_array;
use super::{
    ArrayElementType, ArrayOptions, BuiltinArgs, MultipleValues, ObjectError, Runtime,
    ThreadContext, Word, array_row_major_ref, array_row_major_set, array_shape, row_major_index,
};
use ncl_arrays::{array_element_type, make_array, make_filled_vector};
use ncl_object::package::truth;
use ncl_object::{object_widetag, specialized_array_offset, widetag, with_roots};

fn bit_value(ctx: &ThreadContext, array: Word, index: usize) -> Result<i64, ObjectError> {
    match array_row_major_ref(ctx, array, index)?.as_fixnum() {
        Some(bit @ (0 | 1)) => Ok(bit),
        Some(_) | None => Err(ObjectError::TypeError),
    }
}

fn bit_result(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    dimensions: &[usize],
    first: Word,
    requested: Word,
) -> Result<Word, ObjectError> {
    // CLHS: a nil result argument allocates, and t overwrites the first array.
    let result = if requested == truth() {
        first
    } else if requested != Word::NIL {
        requested
    } else if let &[length] = dimensions {
        make_filled_vector(ctx, runtime, ArrayElementType::Bit, length, Word::fixnum(0))?
    } else {
        make_array(
            ctx,
            runtime,
            dimensions,
            ArrayOptions {
                element_type: ArrayElementType::Bit,
                initial_element: Word::fixnum(0),
                adjustable: false,
                fill_pointer: None,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?
    };
    if array_element_type(ctx, result)? != ArrayElementType::Bit
        || array_shape(ctx, result)? != dimensions
    {
        return Err(ObjectError::TypeError);
    }
    Ok(result)
}

/// Combines the bits of two integers position by position. Only the positions
/// that hold a bit of an array are meaningful in the result.
type BitOperation = fn(i64, i64) -> i64;

/// The payload words of a simple bit vector of `length` bits, or `None` for a
/// bit array with another representation.
fn packed_bits(
    ctx: &ThreadContext,
    array: Word,
    length: usize,
) -> Result<Option<Vec<i64>>, ObjectError> {
    if object_widetag(ctx, array) != Some(widetag::SPECIALIZED_ARRAY) {
        return Ok(None);
    }
    let first = specialized_array_offset::DATA;
    let slots = first..first + ArrayElementType::Bit.data_words(length);
    ctx.read_object_words(array, widetag::SPECIALIZED_ARRAY, slots)?
        .into_iter()
        .map(|word| word.as_fixnum().ok_or(ObjectError::Layout))
        .collect::<Result<_, _>>()
        .map(Some)
}

/// Store `op` of `left` and `right` in `result`, all bit arrays of `length` bits.
fn combine_bits(
    ctx: &mut ThreadContext,
    [left, right, result]: [Word; 3],
    length: usize,
    op: BitOperation,
) -> Result<(), ObjectError> {
    if object_widetag(ctx, result) == Some(widetag::SPECIALIZED_ARRAY)
        && let Some(left) = packed_bits(ctx, left, length)?
        && let Some(right) = packed_bits(ctx, right, length)?
    {
        let mut remaining = length;
        let words: Vec<Word> = left
            .into_iter()
            .zip(right)
            .map(|(left, right)| {
                let used = remaining.min(ArrayElementType::BITS_PER_WORD);
                remaining -= used;
                Word::fixnum(op(left, right) & ((1 << used) - 1))
            })
            .collect();
        return ctx.write_object_words(
            result,
            widetag::SPECIALIZED_ARRAY,
            specialized_array_offset::DATA,
            words.into_iter(),
        );
    }
    for index in 0..length {
        let bit = op(bit_value(ctx, left, index)?, bit_value(ctx, right, index)?) & 1;
        array_row_major_set(ctx, result, index, Word::fixnum(bit))?;
    }
    Ok(())
}

fn bit_operation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    [left, right, requested]: [Word; 3],
    op: BitOperation,
) -> Result<Word, ObjectError> {
    let dimensions = array_shape(ctx, left)?;
    if array_element_type(ctx, left)? != ArrayElementType::Bit
        || array_element_type(ctx, right)? != ArrayElementType::Bit
        || array_shape(ctx, right)? != dimensions
    {
        return Err(ObjectError::TypeError);
    }
    let length = dimensions
        .iter()
        .try_fold(1usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)?;
    with_roots(ctx, &[left, right], |ctx, roots| {
        let [left, right] = roots else {
            return Err(ObjectError::Layout);
        };
        let result = bit_result(ctx, runtime, &dimensions, **left, requested)?;
        combine_bits(ctx, [**left, **right, result], length, op)?;
        Ok(result)
    })
}

pub(super) fn bit_not_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let source = args.required(0)?;
    let requested = args.get(1).unwrap_or(Word::NIL);
    bit_operation(ctx, runtime, [source, source, requested], |bits, _| !bits)
}

pub(super) fn bit_builtin(
    ctx: &mut ThreadContext,
    _: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let array = args.required(0)?;
    let index = row_major_index(&array_shape(ctx, array)?, &args.as_slice()[1..])?;
    bit_value(ctx, array, index).map(Word::fixnum)
}

/// `(sbit simple-bit-array subscript...)`, or a store when a bit follows the
/// subscripts, which is how `(setf sbit)` expands.
pub(super) fn sbit_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let array = array_argument(ctx, args.required(0)?)?;
    if !is_simple_bit_array(ctx, array)? {
        return Err(ObjectError::TypeError);
    }
    let shape = array_shape(ctx, array)?;
    // check-added-lines: allow(index) the subscripts follow the required array.
    match &args.as_slice()[1..] {
        [subscripts @ .., value] if subscripts.len() == shape.len() => {
            store_bit(ctx, runtime, array, subscripts, *value)
        }
        subscripts => bit_value(ctx, array, row_major_index(&shape, subscripts)?).map(Word::fixnum),
    }
}

macro_rules! binary_bit_builtin {
    ($name:ident, $op:expr) => {
        pub(super) fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            let requested = args.get(2).unwrap_or(Word::NIL);
            let arrays = [args.required(0)?, args.required(1)?, requested];
            bit_operation(ctx, runtime, arrays, $op)
        }
    };
}
binary_bit_builtin!(bit_and_builtin, |a, b| a & b);
binary_bit_builtin!(bit_andc1_builtin, |a, b| !a & b);
binary_bit_builtin!(bit_andc2_builtin, |a, b| a & !b);
binary_bit_builtin!(bit_eqv_builtin, |a, b| !(a ^ b));
binary_bit_builtin!(bit_ior_builtin, |a, b| a | b);
binary_bit_builtin!(bit_nand_builtin, |a, b| !(a & b));
binary_bit_builtin!(bit_nor_builtin, |a, b| !(a | b));
binary_bit_builtin!(bit_orc1_builtin, |a, b| !a | b);
binary_bit_builtin!(bit_orc2_builtin, |a, b| a | !b);
binary_bit_builtin!(bit_xor_builtin, |a, b| a ^ b);
