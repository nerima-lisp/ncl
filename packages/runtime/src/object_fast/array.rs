//! `AREF`, `SVREF` and their setters, for fixnum subscripts in bounds.

mod packed;

use std::ptr::NonNull;

use ncl_object::{
    ArrayElementType, BuiltinPackage, ThreadContext, Word, array_offset, simple_vector_offset,
    validate_array_element, widetag,
};
use ncl_sys::Thread;

use super::words::{self, Words};
use super::{Entry, call_generic, in_context};

/// Where an element is, as far as one object can tell.
enum Place {
    /// Payload slot of the simple vector that was looked at.
    Slot(usize),
    /// Element `index` of another object, with that array's element type code.
    Stored {
        storage: Word,
        index: usize,
        element_type: Word,
    },
}

fn subscript(word: Word, bound: usize) -> Option<usize> {
    let index = usize::try_from(word.as_fixnum()?).ok()?;
    (index < bound).then_some(index)
}

fn vector_slot(words: &Words<'_>, index: Word) -> Option<usize> {
    if words.widetag != widetag::SIMPLE_VECTOR {
        return None;
    }
    let length = words.index(simple_vector_offset::LENGTH)?;
    Some(simple_vector_offset::DATA + subscript(index, length)?)
}

/// The element of a non-displaced array of `subscripts.len()` dimensions.
fn array_place(words: &Words<'_>, subscripts: &[Word]) -> Option<Place> {
    let rank = subscripts.len();
    if words.widetag != widetag::NON_SIMPLE_ARRAY || words.index(array_offset::RANK)? != rank {
        return None;
    }
    let mut row_major = 0usize;
    for (axis, &word) in subscripts.iter().enumerate() {
        let dimension = words.index(array_offset::DYNAMIC_BASE + axis)?;
        row_major = row_major
            .checked_mul(dimension)?
            .checked_add(subscript(word, dimension)?)?;
    }
    // After the dimensions: fill pointer, storage, storage offset, flags.
    let metadata = array_offset::DYNAMIC_BASE + rank;
    let flags = words.index(metadata + 3)?;
    if u64::try_from(flags).ok()? & array_offset::FLAG_DISPLACED != 0 {
        return None;
    }
    Some(Place::Stored {
        storage: words.word(metadata + 1)?,
        index: words.index(metadata + 2)?.checked_add(row_major)?,
        element_type: words.word(array_offset::ELEMENT_TYPE)?,
    })
}

fn place(words: &Words<'_>, subscripts: &[Word]) -> Option<Place> {
    if let [index] = subscripts
        && words.widetag == widetag::SIMPLE_VECTOR
    {
        return vector_slot(words, *index).map(Place::Slot);
    }
    array_place(words, subscripts)
}

fn element(context: &mut ThreadContext, array: Word, subscripts: &[Word]) -> Option<Word> {
    let found = words::read(context, array, |words| match place(words, subscripts)? {
        Place::Slot(slot) => words.word(slot).map(Ok),
        Place::Stored { storage, index, .. } => Some(Err((storage, index))),
    })?;
    match found {
        Ok(value) => Some(value),
        Err((storage, index)) => words::read(context, storage, |words| {
            words.word(vector_slot(words, fixnum(index)?)?)
        }),
    }
}

fn fixnum(index: usize) -> Option<Word> {
    i64::try_from(index).ok().map(Word::fixnum)
}

/// Whether an array of the element type coded by `element_type` takes `value`.
/// The first test answers for an integer without the heap lock; the generic
/// setter's own check answers for everything else.
fn accepts(context: &ThreadContext, element_type: Word, value: Word) -> bool {
    let Ok(element_type) = ArrayElementType::from_word(element_type) else {
        return false;
    };
    let integer = value.as_fixnum();
    let decided = match element_type {
        ArrayElementType::Signed => integer.is_some(),
        ArrayElementType::Unsigned => integer.is_some_and(|integer| integer >= 0),
        _ => false, // check-added-lines: allow(wildcard) other types cost the check no lock
    };
    decided || validate_array_element(context, element_type, value).is_ok()
}

fn set_element(
    context: &mut ThreadContext,
    array: Word,
    subscripts: &[Word],
    value: Word,
) -> Option<Word> {
    match words::read(context, array, |words| place(words, subscripts))? {
        Place::Slot(slot) => words::write(context, array, value, |_| Some(slot))?,
        Place::Stored {
            storage,
            index,
            element_type,
        } if accepts(context, element_type, value) => {
            words::write(context, storage, value, |words| {
                vector_slot(words, fixnum(index)?)
            })?;
        }
        Place::Stored { .. } => return None,
    }
    Some(value)
}

fn simple_vector_element(context: &mut ThreadContext, vector: Word, index: Word) -> Option<Word> {
    words::read(context, vector, |words| {
        words.word(vector_slot(words, index)?)
    })
}

fn set_simple_vector_element(
    context: &mut ThreadContext,
    vector: Word,
    index: Word,
    value: Word,
) -> Option<Word> {
    words::write(context, vector, value, |words| vector_slot(words, index))?;
    Some(value)
}

extern "C" fn aref_1(thread: NonNull<Thread>, array: Word, index: Word) -> Word {
    let answer = in_context(thread, |context| element(context, array, &[index]));
    let Some(word) = answer else {
        return call_generic(thread, BuiltinPackage::CommonLisp, "AREF", [array, index]);
    };
    word
}

extern "C" fn aref_2(thread: NonNull<Thread>, array: Word, row: Word, column: Word) -> Word {
    let answer = in_context(thread, |context| element(context, array, &[row, column]));
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::CommonLisp,
            "AREF",
            [array, row, column],
        );
    };
    word
}

extern "C" fn aref_3(
    thread: NonNull<Thread>,
    array: Word,
    plane: Word,
    row: Word,
    column: Word,
) -> Word {
    let answer = in_context(thread, |context| {
        element(context, array, &[plane, row, column])
    });
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::CommonLisp,
            "AREF",
            [array, plane, row, column],
        );
    };
    word
}

extern "C" fn aref_set_1(thread: NonNull<Thread>, array: Word, index: Word, value: Word) -> Word {
    let answer = in_context(thread, |context| {
        set_element(context, array, &[index], value)
    });
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::NclExt,
            "AREF-SET",
            [array, index, value],
        );
    };
    word
}

extern "C" fn aref_set_2(
    thread: NonNull<Thread>,
    array: Word,
    row: Word,
    column: Word,
    value: Word,
) -> Word {
    let answer = in_context(thread, |context| {
        set_element(context, array, &[row, column], value)
    });
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::NclExt,
            "AREF-SET",
            [array, row, column, value],
        );
    };
    word
}

extern "C" fn svref(thread: NonNull<Thread>, vector: Word, index: Word) -> Word {
    let answer = in_context(thread, |context| {
        simple_vector_element(context, vector, index)
    });
    let Some(word) = answer else {
        return call_generic(thread, BuiltinPackage::CommonLisp, "SVREF", [vector, index]);
    };
    word
}

extern "C" fn svref_set(thread: NonNull<Thread>, vector: Word, index: Word, value: Word) -> Word {
    let answer = in_context(thread, |context| {
        set_simple_vector_element(context, vector, index, value)
    });
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::NclExt,
            "SVREF-SET",
            [vector, index, value],
        );
    };
    word
}

/// `(registration name, entry address)` for every entry of this module.
pub(super) fn entries() -> [Entry; 9] {
    [
        ("%AREF-2", ncl_sys::function_address!(aref_1)),
        ("%AREF-3", ncl_sys::function_address!(aref_2)),
        ("%AREF-4", ncl_sys::function_address!(aref_3)),
        (
            "%PACK-SUBSCRIPTS-3",
            ncl_sys::function_address!(packed::pack_subscripts),
        ),
        (
            "%AREF-SET-PACKED-3",
            ncl_sys::function_address!(packed::aref_set_packed),
        ),
        ("%AREF-SET-3", ncl_sys::function_address!(aref_set_1)),
        ("%AREF-SET-4", ncl_sys::function_address!(aref_set_2)),
        ("%SVREF-2", ncl_sys::function_address!(svref)),
        ("%SVREF-SET-3", ncl_sys::function_address!(svref_set)),
    ]
}

#[cfg(test)]
mod tests {
    use ncl_object::{Word, array_offset, widetag};

    use super::{Place, array_place, vector_slot};
    use crate::object_fast::words::Words;

    const HUGE: i64 = 1 << 32;

    /// The payload of a 2 by 3 array: element type, rank, both dimensions,
    /// fill pointer, storage, storage offset, flags.
    fn payload() -> [Word; 8] {
        [0, 2, 2, 3, 0, 0, 0, 0].map(Word::fixnum)
    }

    fn element_index(
        words: &[Word],
        missing: Option<usize>,
        subscripts: [i64; 2],
    ) -> Option<usize> {
        let read = |slot: usize| words.get(slot).copied().filter(|_| missing != Some(slot));
        let looked = Words::new(widetag::NON_SIMPLE_ARRAY, &read);
        match array_place(&looked, &subscripts.map(Word::fixnum))? {
            Place::Stored { index, .. } => Some(index),
            Place::Slot(_) => None,
        }
    }

    #[test]
    fn a_word_that_cannot_be_read_leaves_the_call_to_the_generic_builtin() {
        let words = payload();
        assert_eq!(element_index(&words, None, [1, 2]), Some(5));
        let fill_pointer = array_offset::DYNAMIC_BASE + 2;
        for slot in (0..words.len()).filter(|&slot| slot != fill_pointer) {
            assert_eq!(element_index(&words, Some(slot), [1, 2]), None, "{slot}");
        }
    }

    #[test]
    fn a_count_that_is_not_an_index_leaves_the_call_to_the_generic_builtin() {
        for slot in [1, 2, 3, 6, 7] {
            for bad in [Word::NIL, Word::fixnum(-1)] {
                let mut words = payload();
                words[slot] = bad;
                assert_eq!(element_index(&words, None, [1, 2]), None, "{slot}");
            }
        }
    }

    #[test]
    fn an_index_that_overflows_leaves_the_call_to_the_generic_builtin() {
        let mut words = payload();
        words[2] = Word::fixnum(HUGE);
        words[3] = Word::fixnum(HUGE * 2);
        assert_eq!(element_index(&words, None, [HUGE - 1, 0]), None);
        words[3] = Word::fixnum(HUGE);
        words[6] = Word::fixnum(HUGE);
        assert_eq!(element_index(&words, None, [HUGE - 1, HUGE - 1]), None);
    }

    #[test]
    fn a_vector_without_a_readable_length_has_no_slot() {
        let read = |_| None;
        let looked = Words::new(widetag::SIMPLE_VECTOR, &read);
        assert_eq!(vector_slot(&looked, Word::fixnum(0)), None);
    }
}
