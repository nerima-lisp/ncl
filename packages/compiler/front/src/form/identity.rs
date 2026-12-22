//! Expansion-local identities for objects a form can reference twice.

use std::collections::HashMap;

use ncl_object::{HeapRootedWord, ObjectError, ThreadContext, Word};

/// Assigns expansion-local identities to heap objects.
///
/// An uninterned symbol has no home package, so two of them with the same name
/// are distinct objects, and a literal array, string, or pathname referenced
/// twice must stay one object. Macroexpansion can collect while a form is
/// converted, so each keyed object is also registered as a root and the lookup
/// map is rebuilt from the roots' current values after a collection. The map is
/// rebuilt the same way as [`ncl_object::hash_table`]'s epoch check.
#[derive(Debug, Default)]
pub struct UninternedTable {
    epoch: u64,
    identities: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    roots: Vec<RootedIdentity>,
    next: u32,
}

#[derive(Debug)]
struct RootedIdentity {
    identity: u32,
    word: HeapRootedWord,
}

impl UninternedTable {
    /// Create an empty table that follows `ctx`'s collection epoch.
    #[must_use]
    pub fn new(ctx: &mut ThreadContext) -> Self {
        Self {
            epoch: ctx.thread_access().heap_epoch(),
            ..Self::default()
        }
    }

    /// Return the identity of `object`, assigning one on first sight.
    ///
    /// # Errors
    /// Returns an object-layer error when the object cannot be rooted.
    pub fn identity(&mut self, ctx: &mut ThreadContext, object: Word) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.identities.get(&object) {
            return Ok(*identity);
        }
        let identity = self.next;
        self.next = self.next.wrapping_add(1);
        let word = HeapRootedWord::new(ctx, object)?;
        self.roots.push(RootedIdentity { identity, word });
        self.identities.insert(object, identity);
        Ok(identity)
    }

    /// Rebuild the lookup map from the rooted keys after a collection.
    fn refresh(&mut self, ctx: &mut ThreadContext) {
        let epoch = ctx.thread_access().heap_epoch();
        if self.epoch == epoch {
            return;
        }
        self.epoch = epoch;
        self.identities.clear();
        for rooted in &self.roots {
            self.identities.insert(rooted.word.get(), rooted.identity);
        }
    }
}
