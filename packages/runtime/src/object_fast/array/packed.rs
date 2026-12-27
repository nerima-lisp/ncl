//! The setter of `AREF` through three subscripts.
//!
//! A native entry takes at most four arguments and this store has five, so
//! compiled code first packs the subscripts into one word. Subscripts that do
//! not fit a fixnum together travel as a list, and the generic setter gets the
//! original arguments whenever the store is not answered here.

use std::ptr::NonNull;

use ncl_object::{BuiltinPackage, ThreadContext, Word, car, cdr};
use ncl_sys::Thread;

use super::set_element;
use crate::object_fast::{call_generic, in_context};

const SUBSCRIPT_BITS: u32 = 20;
const SUBSCRIPT_LIMIT: i64 = 1 << SUBSCRIPT_BITS;

fn pack(subscripts: [Word; 3]) -> Option<Word> {
    let packed = subscripts.into_iter().try_fold(0, |packed, subscript| {
        subscript
            .as_fixnum()
            .filter(|index| (0..SUBSCRIPT_LIMIT).contains(index))
            .map(|index| (packed << SUBSCRIPT_BITS) | index)
    });
    packed.map(Word::fixnum)
}

fn unpack(packed: Word) -> Option<[Word; 3]> {
    let packed = packed.as_fixnum()?;
    Some(
        [2, 1, 0].map(|place| {
            Word::fixnum((packed >> (place * SUBSCRIPT_BITS)) & (SUBSCRIPT_LIMIT - 1))
        }),
    )
}

fn listed(context: &ThreadContext, plane: Word) -> Option<[Word; 3]> {
    let row = cdr(context, plane).ok()?;
    let column = cdr(context, row).ok()?;
    let [Ok(plane), Ok(row), Ok(column)] = [plane, row, column].map(|cell| car(context, cell))
    else {
        return None;
    };
    Some([plane, row, column])
}

pub(super) extern "C" fn pack_subscripts(
    thread: NonNull<Thread>,
    plane: Word,
    row: Word,
    column: Word,
) -> Word {
    let subscripts = [plane, row, column];
    let Some(packed) = pack(subscripts) else {
        return call_generic(thread, BuiltinPackage::CommonLisp, "LIST", subscripts);
    };
    packed
}

pub(super) extern "C" fn aref_set_packed(
    thread: NonNull<Thread>,
    array: Word,
    packed: Word,
    value: Word,
) -> Word {
    let unpacked = unpack(packed);
    let answer = unpacked.and_then(|subscripts| {
        in_context(thread, |context| {
            set_element(context, array, &subscripts, value)
        })
    });
    if let Some(word) = answer {
        return word;
    }
    let [plane, row, column] = unpacked
        .or_else(|| in_context(thread, |context| listed(context, packed)))
        .unwrap_or([Word::NIL; 3]);
    call_generic(
        thread,
        BuiltinPackage::NclExt,
        "AREF-SET",
        [array, plane, row, column, value],
    )
}

#[cfg(test)]
mod tests {
    use ncl_object::{Runtime, ThreadContext, Word, make_cons};

    use super::{SUBSCRIPT_LIMIT, listed, pack, unpack};

    #[test]
    fn listed_subscripts_reject_an_improper_tail() {
        let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
        let mut context = ThreadContext::new();
        context
            .register(&runtime)
            .unwrap_or_else(|error| panic!("register: {error:?}"));
        let tail = make_cons(&mut context, &runtime, Word::fixnum(2), Word::fixnum(3))
            .unwrap_or_else(|error| panic!("tail: {error:?}"));
        let head = make_cons(&mut context, &runtime, Word::fixnum(1), tail)
            .unwrap_or_else(|error| panic!("head: {error:?}"));
        assert_eq!(listed(&context, head), None);
    }

    #[test]
    fn packed_subscripts_come_back_in_order() {
        for subscripts in [
            [0, 0, 0],
            [1, 2, 3],
            [SUBSCRIPT_LIMIT - 1, 0, SUBSCRIPT_LIMIT - 1],
            [SUBSCRIPT_LIMIT - 1; 3],
        ] {
            let words = subscripts.map(Word::fixnum);
            let packed = pack(words).unwrap_or(Word::NIL);
            assert_eq!(unpack(packed), Some(words), "{subscripts:?}");
        }
    }

    #[test]
    fn a_subscript_that_does_not_fit_is_not_packed() {
        for bad in [
            Word::fixnum(-1),
            Word::fixnum(SUBSCRIPT_LIMIT),
            Word::NIL,
            Word::character(65),
        ] {
            for place in 0..3 {
                let mut subscripts = [Word::fixnum(1); 3];
                subscripts[place] = bad;
                assert_eq!(pack(subscripts), None, "{bad:?} at {place}");
            }
        }
        assert_eq!(unpack(Word::NIL), None);
    }
}
