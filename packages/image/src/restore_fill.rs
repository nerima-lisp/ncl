//! Fill restored object payloads and resolve serialized references.

use ncl_hash_tables::HashTable;
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, code_offset,
    function_offset, instance_offset, make_simple_vector, number_offset, rplaca, rplacd,
    simple_vector_offset, simple_vector_set, specialized_array_offset, string_offset,
    structure_offset, symbol_offset, widetag,
};
use ncl_sys::StorageCondition;

use crate::error::ImageError;
use crate::record::{Record, Ref};

use super::invalid;

/// Pass 4: write every payload slot and hash-table entry.
#[expect(clippy::too_many_lines, reason = "flat per-kind fill dispatch")]
pub(super) fn fill_objects(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    objects: &[Record],
    slots: &[HeapRootedWord],
) -> Result<(), ImageError> {
    for (id, record) in objects.iter().enumerate() {
        let word = slot(slots, id)?.get();
        match record {
            Record::Symbol {
                flags,
                value,
                function,
                plist,
                ..
            } => {
                let value = resolve(slots, *value)?;
                let function = resolve(slots, *function)?;
                let plist = resolve(slots, *plist)?;
                put_ref(ctx, word, symbol_offset::VALUE, value)?;
                put_ref(ctx, word, symbol_offset::FUNCTION, function)?;
                put_ref(ctx, word, symbol_offset::PLIST, plist)?;
                put(
                    ctx,
                    word,
                    symbol_offset::FLAGS,
                    Word::fixnum(i64::from(*flags)),
                )?;
            }
            Record::Cons { car, cdr } => {
                let car = resolve(slots, *car)?;
                let cdr = resolve(slots, *cdr)?;
                rplaca(ctx, word, car)?;
                rplacd(ctx, word, cdr)?;
            }
            Record::String(value) => {
                put(
                    ctx,
                    word,
                    string_offset::LENGTH,
                    fix(value.chars().count())?,
                )?;
                for (offset, character) in value.chars().enumerate() {
                    put(
                        ctx,
                        word,
                        string_offset::DATA + offset,
                        Word::character(u32::from(character)),
                    )?;
                }
            }
            Record::Vector(elements) => {
                put(
                    ctx,
                    word,
                    simple_vector_offset::LENGTH,
                    fix(elements.len())?,
                )?;
                for (offset, element) in elements.iter().enumerate() {
                    let value = resolve(slots, *element)?;
                    put_ref(ctx, word, simple_vector_offset::DATA + offset, value)?;
                }
            }
            Record::SpecializedArray {
                element_type,
                elements,
            } => {
                let element_type =
                    ArrayElementType::from_word(Word::fixnum(i64::from(*element_type)))?;
                if element_type == ArrayElementType::T {
                    return Err(invalid("array element type"));
                }
                put(
                    ctx,
                    word,
                    specialized_array_offset::ELEMENT_TYPE,
                    element_type.as_word(),
                )?;
                put(
                    ctx,
                    word,
                    specialized_array_offset::LENGTH,
                    fix(elements.len())?,
                )?;
                let elements = elements
                    .iter()
                    .map(|bits| immediate(*bits))
                    .collect::<Result<Vec<_>, _>>()?;
                ctx.write_object_words(
                    word,
                    widetag::SPECIALIZED_ARRAY,
                    specialized_array_offset::DATA,
                    element_type.encode(&elements)?.into_iter(),
                )?;
            }
            Record::Structure { slots: fields } => {
                let layout = runtime.register_structure_layout(fields.len())?;
                put(
                    ctx,
                    word,
                    structure_offset::LAYOUT,
                    Word::fixnum(i64::from(layout.as_u32())),
                )?;
                for (offset, field) in fields.iter().enumerate() {
                    let value = resolve(slots, *field)?;
                    put_ref(ctx, word, structure_offset::SLOTS + offset, value)?;
                }
            }
            Record::Instance {
                class,
                slots: fields,
            } => {
                let vector = make_simple_vector(ctx, runtime, &vec![Word::NIL; fields.len()])?;
                // That allocation can move objects, so references are read after it.
                let word = slot(slots, id)?.get();
                let class = resolve(slots, *class)?;
                put_ref(ctx, word, instance_offset::CLASS, class)?;
                put_ref(ctx, word, instance_offset::SLOT_VECTOR, vector)?;
                put(ctx, word, instance_offset::GENERATION, Word::fixnum(0))?;
                for (offset, field) in fields.iter().enumerate() {
                    let value = resolve(slots, *field)?;
                    simple_vector_set(ctx, vector, offset, value)?;
                }
            }
            Record::Function {
                closure,
                entry,
                name,
                lambda_list,
                code,
                captures,
                builtin,
                ..
            } => {
                if !*closure && !captures.is_empty() {
                    return Err(ImageError::InvalidRecord {
                        kind: "function",
                        reason: "captures on a function that is not a closure",
                    });
                }
                let name = resolve(slots, *name)?;
                let lambda_list = resolve(slots, *lambda_list)?;
                let code = resolve(slots, *code)?;
                if !*closure && builtin.is_some() {
                    continue;
                }
                put(ctx, word, function_offset::ENTRY, fix_u64(*entry)?)?;
                put_ref(ctx, word, function_offset::NAME, name)?;
                put_ref(ctx, word, function_offset::LAMBDA_LIST, lambda_list)?;
                put_ref(ctx, word, function_offset::CODE, code)?;
                for (offset, capture) in captures.iter().enumerate() {
                    let value = resolve(slots, *capture)?;
                    put_ref(ctx, word, function_offset::CAPTURES + offset, value)?;
                }
            }
            Record::CodeObject {
                entry,
                size,
                constants,
                stack_map,
                debug,
            } => {
                put(ctx, word, code_offset::ENTRY, fix_u64(*entry)?)?;
                put(ctx, word, code_offset::SIZE, fix_u64(*size)?)?;
                let constants = resolve(slots, *constants)?;
                let stack_map = resolve(slots, *stack_map)?;
                let debug = resolve(slots, *debug)?;
                put_ref(ctx, word, code_offset::CONSTANTS, constants)?;
                put_ref(ctx, word, code_offset::STACK_MAP, stack_map)?;
                put_ref(ctx, word, code_offset::DEBUG, debug)?;
            }
            Record::Bignum { negative, limbs } => {
                put(
                    ctx,
                    word,
                    number_offset::SIGN,
                    Word::from_bits(u64::from(*negative)),
                )?;
                put(ctx, word, number_offset::LIMB_COUNT, fix(limbs.len())?)?;
                for (offset, pair) in limbs.chunks(2).enumerate() {
                    let first = pair
                        .first()
                        .copied()
                        .ok_or_else(|| invalid("bignum limbs"))?;
                    let packed =
                        u64::from(first) | (pair.get(1).copied().map_or(0, u64::from) << 32);
                    put(
                        ctx,
                        word,
                        number_offset::LIMBS + offset,
                        Word::from_bits(packed),
                    )?;
                }
            }
            Record::Ratio {
                numerator,
                denominator,
            } => {
                if !is_integer(objects, *numerator) || !is_integer(objects, *denominator) {
                    return Err(ImageError::InvalidRecord {
                        kind: "ratio",
                        reason: "component is not an integer",
                    });
                }
                let numerator = resolve(slots, *numerator)?;
                let denominator = resolve(slots, *denominator)?;
                put_ref(ctx, word, number_offset::RATIO_NUMERATOR, numerator)?;
                put_ref(ctx, word, number_offset::RATIO_DENOMINATOR, denominator)?;
            }
            Record::DoubleFloat { bits } => {
                put(
                    ctx,
                    word,
                    number_offset::DOUBLE_BITS,
                    Word::from_bits(*bits),
                )?;
            }
            Record::Complex { real, imag } => {
                if !is_real(objects, *real) || !is_real(objects, *imag) {
                    return Err(ImageError::InvalidRecord {
                        kind: "complex",
                        reason: "component is not a real number",
                    });
                }
                let real = resolve(slots, *real)?;
                let imag = resolve(slots, *imag)?;
                put_ref(ctx, word, number_offset::COMPLEX_REAL, real)?;
                put_ref(ctx, word, number_offset::COMPLEX_IMAG, imag)?;
            }
            Record::HashTable { .. } | Record::Package { .. } => {}
        }
    }
    for (id, record) in objects.iter().enumerate() {
        if let Record::HashTable { entries, .. } = record {
            for (key, value) in entries {
                let table = HashTable::from_word(slot(slots, id)?.get());
                table.insert(ctx, runtime, resolve(slots, *key)?, resolve(slots, *value)?)?;
            }
        }
    }
    Ok(())
}

/// Resolve a reference against the restored object table.
pub(super) fn resolve(slots: &[HeapRootedWord], reference: Ref) -> Result<Word, ImageError> {
    match reference {
        Ref::Immediate(bits) => immediate(bits),
        Ref::Object(id) => {
            let index = usize::try_from(id).map_err(|_| invalid("object reference"))?;
            Ok(slot(slots, index)?.get())
        }
    }
}

/// The root that holds the object with this ID.
pub(super) fn slot(slots: &[HeapRootedWord], id: usize) -> Result<&HeapRootedWord, ImageError> {
    slots.get(id).ok_or_else(|| invalid("object reference"))
}

/// Accept only the words that carry no heap address, which are the only ones a
/// save writes inline.
fn immediate(bits: u64) -> Result<Word, ImageError> {
    let word = Word::from_bits(bits);
    if word.is_fixnum()
        || word.is_character()
        || word.is_unbound()
        || word == Word::NIL
        || word == Word::TRUE
    {
        Ok(word)
    } else {
        Err(invalid("immediate reference"))
    }
}

fn record(objects: &[Record], reference: Ref) -> Option<&Record> {
    match reference {
        Ref::Immediate(_) => None,
        Ref::Object(id) => objects.get(usize::try_from(id).ok()?),
    }
}

fn is_integer(objects: &[Record], reference: Ref) -> bool {
    match reference {
        Ref::Immediate(bits) => Word::from_bits(bits).is_fixnum(),
        Ref::Object(_) => matches!(record(objects, reference), Some(Record::Bignum { .. })),
    }
}

fn is_real(objects: &[Record], reference: Ref) -> bool {
    is_integer(objects, reference)
        || matches!(
            record(objects, reference),
            Some(Record::Ratio { .. } | Record::DoubleFloat { .. })
        )
}

/// Write a reference slot and record the write barrier.
fn put_ref(
    ctx: &mut ThreadContext,
    object: Word,
    slot: usize,
    value: Word,
) -> Result<(), ImageError> {
    put(ctx, object, slot, value)?;
    ctx.thread_access().write_barrier(object, slot);
    Ok(())
}

/// Write a scalar slot.
fn put(ctx: &mut ThreadContext, object: Word, slot: usize, value: Word) -> Result<(), ImageError> {
    if !ctx.thread_access().write_object_word(object, slot, value) {
        return Err(ImageError::Object(ObjectError::Storage(
            StorageCondition::ThreadNotRegistered,
        )));
    }
    Ok(())
}

/// Encode a length as a fixnum.
fn fix(value: usize) -> Result<Word, ImageError> {
    Ok(Word::fixnum(
        i64::try_from(value).map_err(|_| invalid("fixnum"))?,
    ))
}
/// Encode a raw address as a fixnum.
fn fix_u64(value: u64) -> Result<Word, ImageError> {
    Ok(Word::fixnum(
        i64::try_from(value).map_err(|_| invalid("address"))?,
    ))
}

#[cfg(test)]
#[path = "tests_restore_fill.rs"]
mod tests;
