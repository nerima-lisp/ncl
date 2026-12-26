use crate::{ObjectError, ThreadContext};
use core::ops::Range;
use ncl_sys::Word;

#[macro_export]
macro_rules! word_newtype {
    ($name:ident) => {
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub struct $name(Word);
        impl $name {
            #[must_use]
            pub const fn from_word(value: Word) -> Self {
                Self(value)
            }
        }
        impl From<$name> for Word {
            fn from(value: $name) -> Self {
                value.0
            }
        }
        impl $name {
            #[must_use]
            pub const fn as_word(self) -> Word {
                self.0
            }
        }
    };
}

/// Write a value to an object's payload slot.
///
/// # Errors
/// Returns [`ObjectError::Storage`] if the thread cannot write the object slot.
pub fn put(
    ctx: &mut ThreadContext,
    object: Word,
    slot: usize,
    value: Word,
) -> Result<(), ObjectError> {
    ctx.write_object_slot(object, slot, value)
}

/// Read a value from an object's payload slot after checking its widetag.
///
/// # Errors
/// Returns [`ObjectError::TypeError`] if the object's widetag differs from `tag`.
/// Returns [`ObjectError::Storage`] if the thread cannot read the object slot.
pub fn get(ctx: &ThreadContext, object: Word, tag: u8, slot: usize) -> Result<Word, ObjectError> {
    ctx.thread
        .with_object_words(object, |widetag, payload| {
            (widetag == tag).then(|| payload(slot))
        })
        .flatten()
        .ok_or(ObjectError::TypeError)?
        .ok_or(ObjectError::Storage(
            ncl_sys::StorageCondition::ThreadNotRegistered,
        ))
}

impl ThreadContext {
    /// Read the payload slots `slots` of an object whose widetag is `tag`, under
    /// one heap lock.
    ///
    /// The words are not roots: a collection leaves them stale.
    ///
    /// # Errors
    /// Returns [`ObjectError::TypeError`] if the object's widetag differs from `tag`.
    /// Returns [`ObjectError::Layout`] if a slot is outside the object.
    pub fn read_object_words(
        &self,
        object: Word,
        tag: u8,
        slots: Range<usize>,
    ) -> Result<Vec<Word>, ObjectError> {
        self.thread
            .with_object_words(object, |widetag, payload| {
                (widetag == tag).then(|| {
                    // A range that ends inside the object is no longer than the object.
                    let last = slots.clone().next_back().and_then(payload);
                    let mut words = Vec::with_capacity(last.map_or(0, |_| slots.len()));
                    for slot in slots {
                        words.push(payload(slot)?);
                    }
                    Some(words)
                })
            })
            .flatten()
            .ok_or(ObjectError::TypeError)?
            .ok_or(ObjectError::Layout)
    }

    /// Write `values` to consecutive payload slots from `first` of an object whose
    /// widetag is `tag`, with their write barriers, under one heap lock.
    ///
    /// Nothing is written on an error. `values` must not use the heap.
    ///
    /// # Errors
    /// Returns [`ObjectError::TypeError`] if the object's widetag differs from `tag`,
    /// or if it is a symbol, whose function cell only takes atomic stores.
    /// Returns [`ObjectError::Layout`] if the values do not all fit in the object.
    pub fn write_object_words(
        &mut self,
        object: Word,
        tag: u8,
        first: usize,
        values: impl ExactSizeIterator<Item = Word>,
    ) -> Result<(), ObjectError> {
        let mut accepted = false;
        self.thread
            .store_chosen_object_words(object, values, |widetag, _| {
                accepted = widetag == tag && widetag != crate::widetag::SYMBOL;
                accepted.then_some(first)
            })
            .ok_or(if accepted {
                ObjectError::Layout
            } else {
                ObjectError::TypeError
            })
    }
}

/// Convert a host-sized index to a Lisp fixnum.
///
/// # Errors
/// Returns [`ObjectError::Layout`] if `value` does not fit in a fixnum.
pub fn fix(value: usize) -> Result<Word, ObjectError> {
    Ok(Word::fixnum(
        i64::try_from(value).map_err(|_| ObjectError::Layout)?,
    ))
}

pub fn get_function(ctx: &ThreadContext, object: Word, slot: usize) -> Result<Word, ObjectError> {
    ctx.thread
        .with_object_words(object, |widetag, payload| {
            matches!(
                widetag,
                crate::widetag::SIMPLE_FUN | crate::widetag::CLOSURE
            )
            .then(|| payload(slot))
        })
        .flatten()
        .ok_or(ObjectError::TypeError)?
        .ok_or(ObjectError::Layout)
}
