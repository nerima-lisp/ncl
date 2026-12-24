//! Expansion-local identities for objects a form can reference twice.

use std::collections::HashMap;

use ncl_object::{HeapRootedWord, ObjectError, ThreadContext, Word};

use crate::symbols::SymbolRef;

/// Assigns expansion-local identities to symbols and arrays.
///
/// An uninterned symbol has no home package, so two of them with the same name
/// are distinct objects. Macroexpansion can collect while a form is converted,
/// so each keyed object is also registered as a root and the lookup maps are
/// rebuilt from the roots' current values after a collection. The maps are
/// rebuilt the same way as [`ncl_object::hash_table`]'s epoch check.
#[derive(Debug, Default)]
pub struct UninternedTable {
    epoch: u64,
    identities: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    objects: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    specialized_arrays: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    pathnames: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    strings: HashMap<Word, u32>, // check-added-lines: allow(word-table) Rebuilt from rooted keys after every collection.
    identity_roots: Vec<RootedIdentity>,
    object_roots: Vec<RootedIdentity>,
    specialized_array_roots: Vec<RootedIdentity>,
    pathname_roots: Vec<RootedIdentity>,
    string_roots: Vec<RootedIdentity>,
    setf_names: HashMap<SymbolRef, u32>,
    next: u32,
    /// Whether constants refer to the objects written rather than to copies.
    pub(crate) holds_constants: bool,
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

    /// Return the identity of `symbol`, assigning one on first sight.
    ///
    /// # Errors
    /// Returns an object-layer error when the symbol cannot be rooted.
    pub fn identity(&mut self, ctx: &mut ThreadContext, symbol: Word) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.identities.get(&symbol) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, symbol)?;
        self.identity_roots.push(RootedIdentity { identity, word });
        self.identities.insert(symbol, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to an object that the compiled code
    /// refers to directly, holding the object until [`Self::take_objects`].
    ///
    /// # Errors
    /// Returns an object-layer error when the object cannot be rooted.
    pub fn object_identity(
        &mut self,
        ctx: &mut ThreadContext,
        object: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.objects.get(&object) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, object)?;
        self.object_roots.push(RootedIdentity { identity, word });
        self.objects.insert(object, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to a specialized array.
    ///
    /// # Errors
    /// Returns an object-layer error when the array cannot be rooted.
    pub fn specialized_array_identity(
        &mut self,
        ctx: &mut ThreadContext,
        array: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.specialized_arrays.get(&array) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, array)?;
        self.specialized_array_roots
            .push(RootedIdentity { identity, word });
        self.specialized_arrays.insert(array, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to a pathname.
    ///
    /// # Errors
    /// Returns an object-layer error when the pathname cannot be rooted.
    pub(super) fn pathname_identity(
        &mut self,
        ctx: &mut ThreadContext,
        pathname: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.pathnames.get(&pathname) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, pathname)?;
        self.pathname_roots.push(RootedIdentity { identity, word });
        self.pathnames.insert(pathname, identity);
        Ok(identity)
    }

    /// Assign an expansion-local identity to a string.
    ///
    /// # Errors
    /// Returns an object-layer error when the string cannot be rooted.
    pub(super) fn string_identity(
        &mut self,
        ctx: &mut ThreadContext,
        string: Word,
    ) -> Result<u32, ObjectError> {
        self.refresh(ctx);
        if let Some(identity) = self.strings.get(&string) {
            return Ok(*identity);
        }
        let identity = Self::take_identity(&mut self.next);
        let word = HeapRootedWord::new(ctx, string)?;
        self.string_roots.push(RootedIdentity { identity, word });
        self.strings.insert(string, identity);
        Ok(identity)
    }

    /// Return the symbol that stands for the local function `(setf base)`.
    ///
    /// The same `base` always yields the same symbol, so a definition and its
    /// references meet in the lexical environment.
    pub fn setf_name(&mut self, base: &SymbolRef) -> SymbolRef {
        let next = &mut self.next;
        let identity = *self
            .setf_names
            .entry(base.clone())
            .or_insert_with(|| Self::take_identity(next));
        SymbolRef::uninterned(format!("(SETF {base})"), identity)
    }

    /// Hand over the objects held by [`Self::object_identity`] with their
    /// identities.
    pub fn take_objects(&mut self) -> impl Iterator<Item = (u32, HeapRootedWord)> + use<> {
        self.objects.clear();
        std::mem::take(&mut self.object_roots)
            .into_iter()
            .map(|rooted| (rooted.identity, rooted.word))
    }

    /// Hand over the uninterned symbols with their identities.
    pub fn take_symbols(&mut self) -> impl Iterator<Item = (u32, HeapRootedWord)> + use<> {
        self.identities.clear();
        std::mem::take(&mut self.identity_roots)
            .into_iter()
            .map(|rooted| (rooted.identity, rooted.word))
    }

    /// Rebuild the lookup maps from the rooted keys after a collection.
    fn refresh(&mut self, ctx: &mut ThreadContext) {
        let epoch = ctx.thread_access().heap_epoch();
        if self.epoch == epoch {
            return;
        }
        self.epoch = epoch;
        Self::rebuild(&mut self.identities, &self.identity_roots);
        Self::rebuild(&mut self.objects, &self.object_roots);
        Self::rebuild(&mut self.specialized_arrays, &self.specialized_array_roots);
        Self::rebuild(&mut self.pathnames, &self.pathname_roots);
        Self::rebuild(&mut self.strings, &self.string_roots);
    }

    // check-added-lines: allow(word-table) The caller passes a map rebuilt from rooted keys.
    fn rebuild(lookup: &mut HashMap<Word, u32>, roots: &[RootedIdentity]) {
        lookup.clear();
        for rooted in roots {
            lookup.insert(rooted.word.get(), rooted.identity);
        }
    }

    const fn take_identity(next: &mut u32) -> u32 {
        let identity = *next;
        *next = next.wrapping_add(1);
        identity
    }
}
