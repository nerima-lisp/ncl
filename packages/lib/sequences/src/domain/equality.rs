//! `EQUAL` and `EQUALP`.
//!
//! Both predicates are pure and read-only: they never allocate, so no
//! GC rooting is required around the comparisons themselves. The pairs still to
//! compare live on a heap worklist, so length and nesting depth are unbounded;
//! distinct circular structures do not terminate.

use ncl_arrays::{array_element_type, array_has_fill_pointer_p, array_row_major_ref, fill_pointer};
use ncl_hash_tables::{HashTable, HashTest};
use ncl_lib_numbers::real_words_equal;
use ncl_object::{
    ArrayElementType, Bignum, Complex, DoubleFloat, LispError, ObjectError, ObjectRef, Ratio,
    Runtime, ThreadContext, Word, array_dimensions, bignum_limbs, bignum_sign, car, cdr,
    char_downcase, classify_object, complex_imag, complex_real, double_value, fold_character_code,
    ratio_denominator, ratio_numerator, simple_vector_length, simple_vector_ref,
    specialized_array_ref, string_length, string_ref, structure_layout, structure_ref,
};

type Pairs = Vec<(Word, Word)>;
/// `(equal x y)`.
///
/// # Errors
/// Propagates object-layer errors from reading either operand.
pub fn equal(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    every_pair(ctx, left, right, equal_step)
}

/// `(equalp x y)`.
///
/// # Errors
/// Propagates object-layer errors from reading either operand.
pub fn equalp(
    ctx: &ThreadContext,
    runtime: &Runtime,
    left: Word,
    right: Word,
) -> Result<bool, ObjectError> {
    every_pair(ctx, left, right, |ctx, left, right, pending| {
        equalp_step(ctx, runtime, left, right, pending)
    })
}

/// Builtin entry point for `(equal x y)`.
///
/// # Errors
/// Propagates object-layer errors from reading either operand.
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "typed builtin adapters require the shared mutable-context callback signature"
)]
pub fn equal_predicate(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    left: Word,
    right: Word,
) -> Result<Word, LispError> {
    Ok(if equal(ctx, left, right)? {
        Word::TRUE
    } else {
        Word::NIL
    })
}

/// Builtin entry point for `(equalp x y)`.
///
/// # Errors
/// Propagates object-layer errors from reading either operand.
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "typed builtin adapters require the shared mutable-context callback signature"
)]
pub fn equalp_predicate(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    left: Word,
    right: Word,
) -> Result<Word, LispError> {
    Ok(if equalp(ctx, runtime, left, right)? {
        Word::TRUE
    } else {
        Word::NIL
    })
}

/// Applies `step` to `(left, right)` and to every pair it defers, stopping at
/// the first mismatch.
fn every_pair(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    step: impl Fn(&ThreadContext, Word, Word, &mut Pairs) -> Result<bool, ObjectError>,
) -> Result<bool, ObjectError> {
    let mut pending = Pairs::new();
    let mut next = Some((left, right));
    while let Some((left, right)) = next.take().or_else(|| pending.pop()) {
        if left != right && !step(ctx, left, right, &mut pending)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Defers the parts of two conses, the CAR on top.
fn defer_conses(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    pending: &mut Pairs,
) -> Result<bool, ObjectError> {
    if !left.is_cons() || !right.is_cons() {
        return Ok(false);
    }
    pending.push((cdr(ctx, left)?, cdr(ctx, right)?));
    pending.push((car(ctx, left)?, car(ctx, right)?));
    Ok(true)
}

fn equal_step(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    pending: &mut Pairs,
) -> Result<bool, ObjectError> {
    if left.is_cons() || right.is_cons() {
        return defer_conses(ctx, left, right, pending);
    }
    match (classify_object(ctx, left), classify_object(ctx, right)) {
        (
            ObjectRef::SpecializedArray(_)
            | ObjectRef::SimpleVector(_)
            | ObjectRef::Array(_)
            | ObjectRef::String(_),
            ObjectRef::SpecializedArray(_)
            | ObjectRef::SimpleVector(_)
            | ObjectRef::Array(_)
            | ObjectRef::String(_),
        ) => {
            // CLHS limits EQUAL's elementwise array handling to strings and bit
            // vectors; other arrays fall back to identity.
            if (ncl_arrays::is_string(ctx, left) && ncl_arrays::is_string(ctx, right))
                || (bit_vector(ctx, left)? && bit_vector(ctx, right)?)
            {
                defer_elements(ctx, left, right, pending)
            } else {
                Ok(false)
            }
        }
        (
            ObjectRef::Bignum(_)
            | ObjectRef::Ratio(_)
            | ObjectRef::DoubleFloat(_)
            | ObjectRef::Complex(_)
            | ObjectRef::Fixnum(_),
            ObjectRef::Bignum(_)
            | ObjectRef::Ratio(_)
            | ObjectRef::DoubleFloat(_)
            | ObjectRef::Complex(_)
            | ObjectRef::Fixnum(_),
        ) => numeric_equal_exact(ctx, left, right),
        (ObjectRef::Instance(_), ObjectRef::Instance(_)) => {
            ncl_object::hash_table::pathnames_equal(ctx, left, right)
        }
        _ => Ok(false), // check-added-lines: allow(wildcard) ObjectRef is non_exhaustive; remaining kinds compare by eq only.
    }
}

fn equalp_step(
    ctx: &ThreadContext,
    runtime: &Runtime,
    left: Word,
    right: Word,
    pending: &mut Pairs,
) -> Result<bool, ObjectError> {
    if is_number(ctx, left) && is_number(ctx, right) {
        return numeric_equal_by_value(ctx, left, right);
    }
    if left.is_cons() || right.is_cons() {
        return defer_conses(ctx, left, right, pending);
    }
    if let (ObjectRef::Character(a), ObjectRef::Character(b)) =
        (classify_object(ctx, left), classify_object(ctx, right))
    {
        return Ok(fold_character_code(a) == fold_character_code(b));
    }
    match (classify_object(ctx, left), classify_object(ctx, right)) {
        (ObjectRef::String(_), ObjectRef::String(_)) => strings_equal(ctx, left, right, true),
        (ObjectRef::Instance(_), ObjectRef::Instance(_)) => {
            ncl_object::hash_table::pathnames_equal(ctx, left, right)
        }
        (
            ObjectRef::SpecializedArray(_)
            | ObjectRef::SimpleVector(_)
            | ObjectRef::Array(_)
            | ObjectRef::String(_),
            ObjectRef::SpecializedArray(_)
            | ObjectRef::SimpleVector(_)
            | ObjectRef::Array(_)
            | ObjectRef::String(_),
        ) => defer_elements(ctx, left, right, pending),
        (ObjectRef::HashTable(_), ObjectRef::HashTable(_)) => {
            defer_values(ctx, left, right, pending)
        }
        (ObjectRef::Structure(_), ObjectRef::Structure(_)) => {
            defer_slots(ctx, runtime, left, right, pending)
        }
        _ => Ok(false), // check-added-lines: allow(wildcard) ObjectRef is non_exhaustive; remaining kinds compare by eq only.
    }
}

fn is_number(ctx: &ThreadContext, word: Word) -> bool {
    matches!(
        classify_object(ctx, word),
        ObjectRef::Fixnum(_)
            | ObjectRef::Bignum(_)
            | ObjectRef::Ratio(_)
            | ObjectRef::DoubleFloat(_)
            | ObjectRef::Complex(_)
    )
}

fn strings_equal(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    fold: bool,
) -> Result<bool, ObjectError> {
    let length = string_length(ctx, left)?;
    if length != string_length(ctx, right)? {
        return Ok(false);
    }
    for index in 0..length {
        let a = string_ref(ctx, left, index)?;
        let b = string_ref(ctx, right, index)?;
        let matches = if fold {
            char_downcase(a) == char_downcase(b)
        } else {
            a == b
        };
        if !matches {
            return Ok(false);
        }
    }
    Ok(true)
}

fn bit_vector(ctx: &ThreadContext, word: Word) -> Result<bool, ObjectError> {
    if !matches!(
        classify_object(ctx, word),
        ObjectRef::SpecializedArray(_) | ObjectRef::Array(_)
    ) {
        return Ok(false);
    }
    Ok(array_dimensions(ctx, word)?.len() == 1
        && array_element_type(ctx, word)? == ArrayElementType::Bit)
}

/// Shape (dimensions) of any array-like object: string, simple vector,
/// specialized array, or general array.
fn shape_of(ctx: &ThreadContext, word: Word) -> Result<Vec<usize>, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::String(value) => Ok(vec![string_length(ctx, value)?]),
        ObjectRef::SimpleVector(value) => Ok(vec![simple_vector_length(ctx, value)?]),
        ObjectRef::SpecializedArray(_) => array_dimensions(ctx, word),
        ObjectRef::Array(_) => {
            let mut dimensions = array_dimensions(ctx, word)?;
            if let [length] = dimensions.as_mut_slice()
                && array_has_fill_pointer_p(ctx, word)?
            {
                *length = fill_pointer(ctx, word)?;
            }
            Ok(dimensions)
        }
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) non-array kinds are rejected.
    }
}

/// Row-major element access for any array-like object.
fn element_of(ctx: &ThreadContext, word: Word, index: usize) -> Result<Word, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::String(value) => {
            string_ref(ctx, value, index).map(|c| Word::character(u32::from(c)))
        }
        ObjectRef::SimpleVector(value) => simple_vector_ref(ctx, value, index),
        ObjectRef::SpecializedArray(_) => specialized_array_ref(ctx, word, index),
        ObjectRef::Array(_) => array_row_major_ref(ctx, word, index),
        _ => Err(ObjectError::TypeError), // check-added-lines: allow(wildcard) non-array kinds are rejected.
    }
}

/// Defers the elements of two arrays of the same shape.
fn defer_elements(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    pending: &mut Pairs,
) -> Result<bool, ObjectError> {
    let left_shape = shape_of(ctx, left)?;
    if left_shape != shape_of(ctx, right)? {
        return Ok(false);
    }
    let total = left_shape
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)?;
    for index in (0..total).rev() {
        let a = element_of(ctx, left, index)?;
        let b = element_of(ctx, right, index)?;
        if a != b {
            pending.push((a, b));
        }
    }
    Ok(true)
}

/// Defers the slots of two structures of the same class.
fn defer_slots(
    ctx: &ThreadContext,
    runtime: &Runtime,
    left: Word,
    right: Word,
    pending: &mut Pairs,
) -> Result<bool, ObjectError> {
    let layout = structure_layout(ctx, left)?;
    if layout != structure_layout(ctx, right)? {
        return Ok(false);
    }
    let count = runtime
        .structure_layout_size(layout)
        .ok_or(ObjectError::Layout)?;
    for index in (0..count).rev() {
        let a = structure_ref(ctx, left, index)?;
        let b = structure_ref(ctx, right, index)?;
        if a != b {
            pending.push((a, b));
        }
    }
    Ok(true)
}

/// The value that `entries`, taken from a table with `test`, hold under `key`.
///
/// The test of a table takes bit vectors and strings that are not simple by
/// identity. In `EQUAL` and `EQUALP` tables, a key that the test does not find is
/// therefore looked up with [`equal`], which compares their contents.
fn value_under(
    ctx: &ThreadContext,
    test: HashTest,
    entries: &[(Word, Word)],
    key: Word,
) -> Result<Option<Word>, ObjectError> {
    for &(other_key, value) in entries {
        if test.matches(ctx, other_key, key)? {
            return Ok(Some(value));
        }
    }
    if matches!(test, HashTest::Equal | HashTest::Equalp) {
        for &(other_key, value) in entries {
            if equal(ctx, other_key, key)? {
                return Ok(Some(value));
            }
        }
    }
    Ok(None)
}

/// Defers the values that two hash tables hold under the same keys, as
/// [`value_under`] finds them.
fn defer_values(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
    pending: &mut Pairs,
) -> Result<bool, ObjectError> {
    let left = HashTable::from_word(left);
    let right = HashTable::from_word(right);
    let test = left.test(ctx)?;
    if test != right.test(ctx)? || left.count(ctx)? != right.count(ctx)? {
        return Ok(false);
    }
    let mut entries = Vec::new();
    left.for_each_entry(ctx, |key, value| entries.push((key, value)))?;
    let mut others = Vec::new();
    right.for_each_entry(ctx, |key, value| others.push((key, value)))?;
    for (key, value) in entries {
        // `HashTable::get` may rehash and so needs a mutable context; a scan
        // keeps the comparison read-only.
        let Some(other_value) = value_under(ctx, test, &others, key)? else {
            return Ok(false);
        };
        pending.push((other_value, value));
    }
    Ok(true)
}

fn numeric_equal_exact(ctx: &ThreadContext, left: Word, right: Word) -> Result<bool, ObjectError> {
    match (classify_object(ctx, left), classify_object(ctx, right)) {
        (ObjectRef::Fixnum(a), ObjectRef::Fixnum(b)) => Ok(a == b),
        (ObjectRef::Bignum(_), ObjectRef::Bignum(_)) => {
            Ok(bignum_sign(ctx, Bignum::from_word(left))?
                == bignum_sign(ctx, Bignum::from_word(right))?
                && bignum_limbs(ctx, Bignum::from_word(left))?
                    == bignum_limbs(ctx, Bignum::from_word(right))?)
        }
        (ObjectRef::DoubleFloat(_), ObjectRef::DoubleFloat(_)) => {
            Ok(double_value(ctx, DoubleFloat::from_word(left))?.to_bits()
                == double_value(ctx, DoubleFloat::from_word(right))?.to_bits())
        }
        (ObjectRef::Ratio(_), ObjectRef::Ratio(_)) => Ok(numeric_equal_exact(
            ctx,
            ratio_numerator(ctx, Ratio::from_word(left))?,
            ratio_numerator(ctx, Ratio::from_word(right))?,
        )? && numeric_equal_exact(
            ctx,
            ratio_denominator(ctx, Ratio::from_word(left))?,
            ratio_denominator(ctx, Ratio::from_word(right))?,
        )?),
        (ObjectRef::Complex(_), ObjectRef::Complex(_)) => Ok(numeric_equal_exact(
            ctx,
            complex_real(ctx, Complex::from_word(left))?,
            complex_real(ctx, Complex::from_word(right))?,
        )? && numeric_equal_exact(
            ctx,
            complex_imag(ctx, Complex::from_word(left))?,
            complex_imag(ctx, Complex::from_word(right))?,
        )?),
        _ => Ok(false), // check-added-lines: allow(wildcard) mismatched or non-numeric kinds are not equal.
    }
}

fn numeric_equal_by_value(
    ctx: &ThreadContext,
    left: Word,
    right: Word,
) -> Result<bool, ObjectError> {
    if let (ObjectRef::Complex(_), ObjectRef::Complex(_)) =
        (classify_object(ctx, left), classify_object(ctx, right))
    {
        return Ok(real_words_equal(
            ctx,
            complex_real(ctx, Complex::from_word(left))?,
            complex_real(ctx, Complex::from_word(right))?,
        )? && real_words_equal(
            ctx,
            complex_imag(ctx, Complex::from_word(left))?,
            complex_imag(ctx, Complex::from_word(right))?,
        )?);
    }
    if matches!(classify_object(ctx, left), ObjectRef::Complex(_))
        || matches!(classify_object(ctx, right), ObjectRef::Complex(_))
    {
        // A complex is only `equalp` to a non-complex if its imaginary part
        // is zero.
        let (complex, other) = if matches!(classify_object(ctx, left), ObjectRef::Complex(_)) {
            (left, right)
        } else {
            (right, left)
        };
        return Ok(real_words_equal(
            ctx,
            complex_imag(ctx, Complex::from_word(complex))?,
            Word::fixnum(0),
        )? && real_words_equal(
            ctx,
            complex_real(ctx, Complex::from_word(complex))?,
            other,
        )?);
    }
    real_words_equal(ctx, left, right)
}
