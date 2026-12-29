//! Words a library keeps as precise roots for the runtime's life.

use super::{RootedWord, Runtime};
use crate::Word;
use std::sync::PoisonError;

impl Runtime {
    /// Run a class-table or superclass update and invalidate CLOS class caches.
    ///
    /// # Errors
    /// Returns an allocation or object error, or the error returned by `update`.
    pub fn with_class_generation_change<T>(
        &self,
        ctx: &mut crate::ThreadContext,
        update: impl FnOnce(&mut crate::ThreadContext) -> Result<T, crate::ObjectError>,
    ) -> Result<T, crate::ObjectError> {
        let Some(mut cell) = self.library_word("%CLOS-CLASS-GENERATION") else {
            return update(ctx);
        };
        crate::with_root(ctx, &mut cell, |ctx, cell| {
            let mut next = crate::make_cons(ctx, self, Word::NIL, Word::NIL)?;
            crate::with_root(ctx, &mut next, |ctx, next| {
                let result = update(ctx);
                crate::rplaca(ctx, *cell, *next)?;
                result
            })
        })
    }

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
