//! Structure slot reads, writes and the type predicate.

use std::ptr::NonNull;

use ncl_object::{BuiltinPackage, StructureLayout, Word, structure_offset, widetag};
use ncl_sys::{Thread, with_native_context};

use super::words::{self, Words};
use super::{Entry, call_generic, in_context};
use crate::support::NativeInvocation;

/// The slot at `index`, when `layout` is the object's own layout. An included
/// layout is left to the generic builtin, which follows the chain.
fn slot_of(words: &Words<'_>, index: Word, layout: Word) -> Option<usize> {
    if words.widetag != widetag::STRUCTURE || words.word(structure_offset::LAYOUT)? != layout {
        return None;
    }
    let index = usize::try_from(index.as_fixnum()?).ok()?;
    structure_offset::SLOTS.checked_add(index)
}

extern "C" fn structure_ref(
    thread: NonNull<Thread>,
    object: Word,
    index: Word,
    layout: Word,
) -> Word {
    let answer = in_context(thread, |context| {
        words::read(context, object, |words| {
            words.word(slot_of(words, index, layout)?)
        })
    });
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::CommonLisp,
            "%STRUCTURE-REF",
            [object, index, layout],
        );
    };
    word
}

extern "C" fn structure_set(
    thread: NonNull<Thread>,
    object: Word,
    index: Word,
    value: Word,
    layout: Word,
) -> Word {
    let answer = in_context(thread, |context| {
        words::write(context, object, value, |words| {
            slot_of(words, index, layout)
        })?;
        Some(value)
    });
    let Some(word) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::CommonLisp,
            "%STRUCTURE-SET",
            [object, index, value, layout],
        );
    };
    word
}

extern "C" fn structure_predicate(thread: NonNull<Thread>, object: Word, expected: Word) -> Word {
    let answer = with_native_context(thread, |invocation: &mut NativeInvocation<'_>| {
        let expected = u32::try_from(expected.as_fixnum()?).ok()?;
        let layout = words::read(invocation.context, object, |words| {
            (words.widetag == widetag::STRUCTURE).then(|| words.index(structure_offset::LAYOUT))?
        });
        let Some(layout) = layout else {
            return Some(Word::NIL);
        };
        let layout = StructureLayout::from(u32::try_from(layout).ok()?);
        let is_a = invocation
            .object
            .structure_layout_is_a(layout, StructureLayout::from(expected));
        Some(if is_a { Word::TRUE } else { Word::NIL })
    });
    let Some(Some(word)) = answer else {
        return call_generic(
            thread,
            BuiltinPackage::CommonLisp,
            "%STRUCTURE-P",
            [object, expected],
        );
    };
    word
}

/// `(registration name, entry address)` for every entry of this module.
pub(super) fn entries() -> [Entry; 3] {
    [
        (
            "%%STRUCTURE-REF-3",
            ncl_sys::function_address!(structure_ref),
        ),
        (
            "%%STRUCTURE-SET-4",
            ncl_sys::function_address!(structure_set),
        ),
        (
            "%%STRUCTURE-P-2",
            ncl_sys::function_address!(structure_predicate),
        ),
    ]
}
