use super::{OwnedThread, RootToken, Thread};
use crate::{CodeError, CodeObjectMetadata, CodePtr, StorageCondition, Word};
use core::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

/// Object payload cells that participate in native call publication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AtomicObjectWordCell {
    /// The native entry address in a SIMPLE-FUN or CLOSURE object.
    FunctionEntry,
    /// The current callable function object in a SYMBOL.
    SymbolFunction,
}

impl AtomicObjectWordCell {
    /// Return the pointer lowtag and payload slot for this object cell.
    #[must_use]
    pub const fn layout(self) -> (u8, usize) {
        // These lowtags match the `repr(u8)` discriminants in `LowTag`.
        match self {
            Self::FunctionEntry => (7, 0),
            Self::SymbolFunction => (7, 1),
        }
    }

    /// Whether `widetag` identifies an object type that contains this cell.
    #[must_use]
    pub const fn accepts_widetag(self, widetag: u8) -> bool {
        match self {
            Self::FunctionEntry => matches!(widetag, 8 | 9),
            Self::SymbolFunction => widetag == 1,
        }
    }
}

impl Thread {
    /// Run `look` on the widetag and payload words of a header object under one
    /// heap lock. `look` must not use the heap. `None` without a header object.
    pub fn with_object_words<T>(
        &self,
        object: Word,
        look: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> T,
    ) -> Option<T> {
        self.heap()?.with_words(object, look)
    }

    /// Store `values` in consecutive payload slots from the one `choose` picks,
    /// with their write barriers, under one heap lock. Neither `values` nor
    /// `choose` may use the heap. `None` when nothing was stored, which includes
    /// values that do not all fit.
    pub fn store_chosen_object_words(
        &mut self,
        object: Word,
        values: impl ExactSizeIterator<Item = Word>,
        choose: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> Option<usize>,
    ) -> Option<()> {
        self.heap()?.store_chosen_words(object, values, choose)
    }
}

/// Acquire-load a function entry or symbol function cell.
#[must_use]
pub fn load_object_word_acquire(
    thread: &Thread,
    object: Word,
    cell: AtomicObjectWordCell,
) -> Option<Word> {
    let slot = atomic_object_word_cell(thread, object, cell)?;
    // SAFETY: the validated widetag identifies a function or symbol layout whose fixed prefix
    // contains this cell. The heap retains backing storage until heap destruction, and all shared
    // accesses to this cell use atomics after object initialization.
    let entry = unsafe { AtomicU64::from_ptr(slot) }.load(Ordering::Acquire);
    Some(Word::from_bits(entry))
}

/// Release-store a function entry or symbol function cell.
pub fn store_object_word_release(
    thread: &Thread,
    object: Word,
    cell: AtomicObjectWordCell,
    value: Word,
) -> bool {
    let Some(slot) = atomic_object_word_cell(thread, object, cell) else {
        return false;
    };
    // SAFETY: the validated widetag identifies a function or symbol layout whose fixed prefix
    // contains this cell. The heap retains backing storage until heap destruction, and all shared
    // accesses to this cell use atomics after object initialization.
    unsafe { AtomicU64::from_ptr(slot) }.store(value.bits(), Ordering::Release);
    true
}

fn atomic_object_word_cell(
    thread: &Thread,
    object: Word,
    cell: AtomicObjectWordCell,
) -> Option<*mut u64> {
    let (lowtag, slot) = cell.layout();
    let widetag = crate::object_widetag(thread, object)?;
    if object.lowtag() != lowtag || !cell.accepts_widetag(widetag) {
        return None;
    }
    let address = object.address().checked_add(
        slot.checked_add(1)?
            .checked_mul(core::mem::size_of::<u64>())?,
    )?;
    if address % core::mem::align_of::<AtomicU64>() != 0 {
        return None;
    }
    Some(core::ptr::with_exposed_provenance_mut(address))
}

/// Restricted access to native, heap, and root operations on a thread.
///
/// This view does not expose runtime-error payload mutation or consumption.
#[derive(Debug)]
pub struct ThreadAccess<'a> {
    thread: &'a mut OwnedThread,
}

impl<'a> ThreadAccess<'a> {
    /// Borrow a thread through this restricted API.
    pub const fn new(thread: &'a mut OwnedThread) -> Self {
        Self { thread }
    }

    /// Return the thread's address for synchronous native entry calls.
    #[must_use]
    pub const fn as_non_null(&mut self) -> NonNull<Thread> {
        self.thread.pointer()
    }

    /// Return the address used to identify this thread within the process.
    #[must_use]
    pub fn identity(&self) -> usize {
        self.thread.pointer().as_ptr().addr()
    }

    /// Whether any typed runtime-error source is pending.
    #[must_use]
    pub const fn runtime_error_pending(&self) -> bool {
        self.thread.get().runtime_error_pending()
    }

    /// Return the machine-visible multiple-value area.
    #[must_use]
    pub const fn multiple_values(&self) -> &[Word] {
        self.thread.get().multiple_values()
    }

    /// Return the number of live words in the multiple-value area.
    #[must_use]
    pub const fn multiple_value_count(&self) -> usize {
        self.thread.get().mv_count()
    }

    /// Return the number of active generated-code handler frames.
    #[must_use]
    pub const fn handler_depth(&self) -> usize {
        self.thread.get().handler_depth()
    }

    /// Return the number of active cleanup frames that `unwind-protect` can run.
    #[must_use]
    pub const fn cleanup_depth(&self) -> usize {
        self.thread.get().cleanup_depth()
    }

    /// Register another thread with the heap associated with this thread.
    ///
    /// # Errors
    /// Returns [`StorageCondition::ThreadNotRegistered`] when this thread has
    /// no associated heap.
    pub fn register_thread_with(&self, thread: &mut Thread) -> Result<(), StorageCondition> {
        crate::register_thread_with_thread(self.thread, thread)
    }

    /// Prepare code metadata for PC lookup through this thread.
    ///
    /// # Errors
    /// Returns [`CodeError::NotRegistered`] when this thread has no heap.
    pub fn register_code(
        &self,
        code: &CodePtr,
        metadata: CodeObjectMetadata,
    ) -> Result<(), CodeError> {
        crate::register_code(self.thread, code, metadata)
    }

    /// Hand published code to the heap; it is released once `owner` dies.
    pub fn manage_code(&self, code: CodePtr, owner: Word) {
        if let Some(heap) = self.thread.heap() {
            heap.manage_code(code, owner);
        }
    }

    /// Whether enough code was published to be worth a full collection.
    #[must_use]
    pub fn code_collection_due(&self) -> bool {
        self.thread
            .heap()
            .is_some_and(crate::Heap::code_collection_due)
    }

    /// The `CODE` object owning the range that contains `pc`.
    #[must_use]
    pub fn code_owner(&self, pc: usize) -> Option<Word> {
        self.thread.heap()?.code_owner(pc)
    }

    /// Count the code ranges whose lifetime the heap currently manages.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    #[must_use]
    pub fn managed_code_count_for_test(&self) -> usize {
        self.thread
            .heap()
            .map_or(0, crate::heap::Heap::managed_code_count_for_test)
    }

    /// Remove code metadata after abandoning an unpublished compilation.
    #[must_use]
    pub fn unregister_code(&self, code: &CodePtr) -> Option<CodeObjectMetadata> {
        crate::unregister_code(self.thread, code)
    }

    /// Acquire-load a function object's native entry cell.
    #[must_use]
    pub fn load_function_entry_acquire(&self, function: Word) -> Option<Word> {
        load_object_word_acquire(self.thread, function, AtomicObjectWordCell::FunctionEntry)
    }

    /// Release-store a function object's native entry cell.
    pub fn store_function_entry_release(&mut self, function: Word, entry: Word) -> bool {
        store_object_word_release(
            self.thread,
            function,
            AtomicObjectWordCell::FunctionEntry,
            entry,
        )
    }

    /// Request and publish a safepoint when one is pending.
    pub fn poll_safepoint(&mut self) {
        crate::poll_safepoint(self.thread);
    }

    /// Request a poll at the next generated safepoint.
    pub const fn request_poll(&mut self) {
        self.thread.get_mut().request_poll();
    }

    /// Disable conservative stack and saved-register scans for a regression that needs the
    /// collect to relocate a word whose address remains in a caller frame.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn set_conservative_scan_for_test(&self, enabled: bool) {
        if let Some(heap) = self.thread.heap() {
            heap.set_conservative_scan_for_test(enabled);
        }
    }

    /// Inject a one-shot allocation failure in the registered test heap.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn set_fail_allocation_after_for_test(
        &self,
        count: usize,
    ) -> Result<(), crate::StorageCondition> {
        let heap = self
            .thread
            .heap()
            .ok_or(crate::StorageCondition::ThreadNotRegistered)?;
        heap.set_fail_allocation_after_for_test(count);
        Ok(())
    }

    /// Capture a generated native frame for precise relocation.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn capture_native_frame(&mut self, frame_fp: usize, return_pc: usize) {
        self.thread.capture_native_frame(frame_fp, return_pc);
    }

    /// Enter a foreign or native section.
    pub fn enter_native(&mut self) {
        crate::enter_native(self.thread);
    }

    /// Leave a foreign or native section and deliver a pending poll.
    pub fn leave_native(&mut self) {
        crate::leave_native(self.thread);
    }

    /// Add a mutable slot to the precise root set.
    pub fn push_root(&mut self, value: &mut Word) -> RootToken {
        crate::push_root(self.thread, value)
    }

    /// Remove the most recent precise root.
    pub fn pop_root(&mut self, token: RootToken) -> bool {
        crate::pop_root(self.thread, token)
    }

    /// Register a contiguous set of precise root slots.
    pub fn register_root_set(&mut self, values: &mut [Word]) -> RootToken {
        crate::register_root_set(self.thread, values)
    }

    /// Read a header-object payload word through this thread.
    #[must_use]
    pub fn read_object_word(&self, object: Word, slot: usize) -> Option<Word> {
        crate::read_object_word(self.thread, object, slot)
    }

    /// Run `look` on the widetag and payload words of a header object under one
    /// heap lock. `look` must not use the heap. `None` without a header object.
    pub fn with_object_words<T>(
        &self,
        object: Word,
        look: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> T,
    ) -> Option<T> {
        self.thread.with_object_words(object, look)
    }

    /// Read a word that `object` holds or leads to, under one heap lock. `follow`
    /// sees the widetag and payload words of `object` and names the header object
    /// to read, which may be `object` itself; `look` sees that one. Neither may
    /// use the heap.
    pub fn read_followed<R, T>(
        &self,
        object: Word,
        follow: impl FnOnce(u8, &[u64]) -> Option<(Word, R)>,
        look: impl FnOnce(R, u8, &[u64]) -> Option<T>,
    ) -> Option<T> {
        self.thread.heap()?.read_followed(object, follow, look)
    }

    /// Store `value`, with its write barrier, in a payload slot of an object that
    /// `object` is or leads to, under one heap lock. `follow` names the object as
    /// in `read_followed` and `choose` picks its slot. `None` when nothing was
    /// stored.
    pub fn store_followed<R>(
        &mut self,
        object: Word,
        value: Word,
        follow: impl FnOnce(u8, &[u64]) -> Option<(Word, R)>,
        choose: impl FnOnce(R, u8, &[u64]) -> Option<usize>,
    ) -> Option<()> {
        let heap = self.thread.heap()?;
        heap.store_followed(object, value, follow, choose)
    }

    /// Store `value` in the payload slot `choose` picks, with its write barrier,
    /// under one heap lock. `choose` must not use the heap. `None` when nothing
    /// was stored.
    pub fn store_chosen_object_word(
        &mut self,
        object: Word,
        value: Word,
        choose: impl FnOnce(u8, &dyn Fn(usize) -> Option<Word>) -> Option<usize>,
    ) -> Option<()> {
        self.thread.heap()?.store_chosen_word(object, value, choose)
    }

    /// Write a header-object payload word through this thread.
    pub fn write_object_word(&mut self, object: Word, slot: usize, value: Word) -> bool {
        crate::write_object_word(self.thread, object, slot, value)
    }

    /// Record a reference store for the generational collector.
    pub fn write_barrier(&mut self, object: Word, slot: usize) {
        crate::write_barrier(self.thread.pointer(), object, slot);
    }

    /// Return the collection epoch of this thread's heap.
    #[must_use]
    pub fn heap_epoch(&self) -> u64 {
        crate::heap_epoch(self.thread)
    }

    /// Return the current mutator's requested Lisp-heap bytes since its last collection.
    #[must_use]
    pub const fn bytes_cons_since_gc(&self) -> usize {
        self.thread.get().bytes_cons
    }

    /// Return the heap's cumulative forwarded-object count for GC stress tests.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    #[must_use]
    pub fn forwarded_object_count_for_test(&self) -> usize {
        self.thread
            .heap()
            .map_or(0, crate::heap::Heap::forwarded_object_count_for_test)
    }

    /// Whether each registered root has its exact forwarded or unchanged live value.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    #[must_use]
    pub fn registered_root_slots_are_live_and_forwarded_for_test(&self) -> bool {
        self.thread
            .heap()
            .is_some_and(crate::heap::Heap::registered_root_slots_are_live_and_forwarded_for_test)
    }

    /// Return the number of objects moved by the most recent collection.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    #[must_use]
    pub fn moved_objects_last_gc_for_test(&self) -> usize {
        self.thread
            .heap()
            .map_or(0, crate::heap::Heap::moved_objects_last_gc_for_test)
    }

    /// Return the number of empty page groups that still have backing.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    #[must_use]
    pub fn empty_committed_groups_for_test(&self) -> usize {
        self.thread
            .heap()
            .map_or(0, crate::heap::Heap::empty_committed_groups_for_test)
    }

    /// Invoke published native code using the architecture entry convention.
    ///
    /// `argc` is the total argument count, and `arguments` carries the first
    /// four words. `rest` is the address, encoded as `u64`, of any remaining
    /// contiguous words, or zero when there are none. Keep those words alive
    /// until this synchronous call returns.
    pub fn invoke_entry(
        &mut self,
        code: &CodePtr,
        entry_offset: usize,
        argc: u64,
        arguments: [u64; 4],
        rest: u64,
    ) -> (u64, u64) {
        crate::invoke_entry(
            code,
            entry_offset,
            self.as_non_null().as_ptr(),
            argc,
            arguments,
            rest,
        )
    }

    /// Invoke a published native entry with an explicit function object.
    ///
    /// The argument layout and lifetime match [`Self::invoke_entry`].
    pub fn invoke_entry_with_function(
        &mut self,
        code: &CodePtr,
        entry_offset: usize,
        function_object: u64,
        argc: u64,
        arguments: [u64; 4],
        rest: u64,
    ) -> (u64, u64) {
        crate::invoke_entry_with_function(
            code,
            entry_offset,
            self.as_non_null().as_ptr(),
            function_object,
            argc,
            arguments,
            rest,
        )
    }

    /// Invoke a published native entry address with an explicit function object.
    ///
    /// The argument layout and lifetime match [`Self::invoke_entry`].
    pub fn invoke_entry_with_function_address(
        &mut self,
        entry: usize,
        function_object: u64,
        argc: u64,
        arguments: [u64; 4],
        rest: u64,
    ) -> (u64, u64) {
        crate::invoke_entry_with_function_address(
            entry,
            self.as_non_null().as_ptr(),
            function_object,
            argc,
            arguments,
            rest,
        )
    }
}

#[cfg(test)]
mod tests;
