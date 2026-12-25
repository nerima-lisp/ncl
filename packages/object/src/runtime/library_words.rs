//! Words a library keeps as precise roots for the runtime's life.

use super::{RootedWord, Runtime};
use crate::Word;
use std::sync::PoisonError;

impl Runtime {
    /// Keep `word` under `name` as a precise root, replacing an earlier word.
    ///
    /// A library registers, once, what its builtins would otherwise look up by
    /// name on every call. The collector updates the stored word when the
    /// object moves.
    pub fn register_library_word(&self, name: &'static str, word: Word) {
        // The root registry holds the slot's address, so a replaced word is
        // written into the existing slot instead of dropping it.
        self.library_words
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(name)
            .and_modify(|root| *root.slot = word)
            .or_insert_with(|| RootedWord::new(&self.heap, word));
    }

    /// The word registered under `name`, at its current address.
    #[must_use]
    pub fn library_word(&self, name: &str) -> Option<Word> {
        self.library_words
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .map(RootedWord::get)
    }
}
