//! Handler, restart, cleanup, and catch record chains.
//!
//! A restart is an instance of the class `RESTART`; the other records are Lisp
//! simple vectors. This module keeps their chain operations behind typed opaque
//! handles.

#![expect(
    clippy::redundant_pub_crate,
    reason = "typed records stay private to this crate"
)]

use ncl_object::{
    Instance, ObjectError, ObjectRef, ThreadContext, Word, classify_object, simple_vector_ref,
    slot_ref, slot_set,
};

/// Opaque handler-cluster record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HandlerRecord(Word);

/// Opaque restart record in the handler-cluster chain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RestartRecord(Word);

/// Opaque cleanup-chain record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CleanupRecord(Word);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClusterRecord {
    Handler(HandlerRecord),
    Restart(RestartRecord),
}

impl ClusterRecord {
    pub(crate) fn from_word(ctx: &ThreadContext, word: Word) -> Result<Self, ObjectError> {
        if matches!(classify_object(ctx, word), ObjectRef::Instance(_)) {
            Ok(Self::Restart(RestartRecord(word)))
        } else if simple_vector_ref(ctx, word, KIND)? == HANDLER_TAG {
            Ok(Self::Handler(HandlerRecord(word)))
        } else {
            Err(ObjectError::Layout)
        }
    }
}

impl HandlerRecord {
    pub(crate) const fn from_word(word: Word) -> Self {
        Self(word)
    }

    pub(crate) fn class(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        simple_vector_ref(ctx, self.0, HANDLER_CLASS)
    }

    pub(crate) fn function(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        simple_vector_ref(ctx, self.0, HANDLER_FUNCTION)
    }

    /// Read this record's previous handler-cluster record.
    pub(crate) fn previous(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        simple_vector_ref(ctx, self.0, HANDLER_PREVIOUS)
    }

    /// Read this record's dynamic depth.
    pub(crate) fn depth(self, ctx: &ThreadContext) -> Result<i64, ObjectError> {
        Ok(simple_vector_ref(ctx, self.0, HANDLER_DEPTH)?
            .as_fixnum()
            .unwrap_or(0))
    }
}

impl RestartRecord {
    pub(crate) const fn from_word(word: Word) -> Self {
        Self(word)
    }

    fn slot(self, ctx: &ThreadContext, index: usize) -> Result<Word, ObjectError> {
        slot_ref(ctx, Instance::from_word(self.0), index)
    }

    pub(crate) fn name(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_NAME)
    }

    pub(crate) fn function(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_FUNCTION)
    }

    /// The string or function that reports this restart, or `NIL`.
    pub(crate) fn report(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_REPORT)
    }

    pub(crate) fn interactive(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_INTERACTIVE)
    }

    pub(crate) fn test(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_TEST)
    }

    /// The conditions `WITH-CONDITION-RESTARTS` associates with this restart,
    /// innermost first.
    pub(crate) fn conditions(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_CONDITIONS)
    }

    pub(crate) fn set_conditions(
        self,
        ctx: &mut ThreadContext,
        conditions: Word,
    ) -> Result<(), ObjectError> {
        slot_set(
            ctx,
            Instance::from_word(self.0),
            RESTART_CONDITIONS,
            conditions,
        )
    }

    /// Read this record's previous handler-cluster record.
    pub(crate) fn previous(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        self.slot(ctx, RESTART_PREVIOUS)
    }

    /// Read this record's dynamic depth.
    pub(crate) fn depth(self, ctx: &ThreadContext) -> Result<i64, ObjectError> {
        Ok(self.slot(ctx, RESTART_DEPTH)?.as_fixnum().unwrap_or(0))
    }
}

impl CleanupRecord {
    pub(crate) const fn from_word(word: Word) -> Self {
        Self(word)
    }

    /// Read this record's previous cleanup record.
    pub(crate) fn previous(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        simple_vector_ref(ctx, self.0, CLEANUP_PREVIOUS)
    }

    /// Read this record's dynamic depth.
    pub(crate) fn depth(self, ctx: &ThreadContext) -> Result<i64, ObjectError> {
        Ok(simple_vector_ref(ctx, self.0, CLEANUP_DEPTH)?
            .as_fixnum()
            .unwrap_or(0))
    }
}

/// Index of the leading record-kind tag of a handler record.
pub(crate) const KIND: usize = 0;
/// Kind tag for a handler record.
pub(crate) const HANDLER_TAG: Word = Word::fixnum(0);

/// Index of the handler record's class slot.
pub(crate) const HANDLER_CLASS: usize = 1;
pub(crate) const HANDLER_FUNCTION: usize = 2;
/// Index of the handler record's previous slot.
pub(crate) const HANDLER_PREVIOUS: usize = 3;
/// Index of the handler record's depth slot.
pub(crate) const HANDLER_DEPTH: usize = 4;

/// Index of the restart record's name slot.
const RESTART_NAME: usize = 0;
/// Index of the restart record's function slot.
const RESTART_FUNCTION: usize = 1;
/// Index of the restart record's report slot.
const RESTART_REPORT: usize = 2;
/// Index of the restart record's interactive-function slot.
const RESTART_INTERACTIVE: usize = 3;
/// Index of the restart record's test-function slot.
const RESTART_TEST: usize = 4;
/// Index of the restart record's previous slot.
const RESTART_PREVIOUS: usize = 5;
/// Index of the restart record's depth slot.
const RESTART_DEPTH: usize = 6;
/// Index of the restart record's associated-condition list.
const RESTART_CONDITIONS: usize = 7;

/// Index of the cleanup record's previous slot.
pub(crate) const CLEANUP_PREVIOUS: usize = 1;
/// Index of the cleanup record's depth slot.
pub(crate) const CLEANUP_DEPTH: usize = 2;

/// Read the handler-cluster chain head.
pub fn cluster_head(ctx: &ThreadContext) -> Word {
    ctx.condition_handler_head()
}

/// Write the handler-cluster chain head, preserving the other pointers.
pub fn set_cluster_head(ctx: &mut ThreadContext, head: Word) {
    ctx.set_condition_handler_head(head);
}

/// Read the cleanup chain head.
pub fn cleanup_head(ctx: &ThreadContext) -> Word {
    let (_, cleanup, _) = ctx.control_pointers();
    cleanup.map_or(Word::NIL, word_from_pointer)
}

/// Write the cleanup chain head, preserving the other pointers.
pub const fn set_cleanup_head(ctx: &mut ThreadContext, head: Word) {
    let (handler, _, catch) = ctx.control_pointers();
    ctx.set_control_pointers(handler, pointer_from_word(head), catch);
}

fn word_from_pointer(pointer: usize) -> Word {
    u64::try_from(pointer).map_or(Word::NIL, Word::from_bits)
}

#[cfg(target_pointer_width = "64")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "The 64-bit conversion keeps the Option signature used by the checked 32-bit conversion."
)]
const fn pointer_from_word(word: Word) -> Option<usize> {
    Some(usize::from_ne_bytes(word.bits().to_ne_bytes()))
}

#[cfg(target_pointer_width = "32")]
const fn pointer_from_word(word: Word) -> Option<usize> {
    usize::try_from(word.bits()).ok()
}

/// Read the `previous` link of a handler-cluster record.
pub fn record_previous(ctx: &ThreadContext, record: Word) -> Result<Word, ObjectError> {
    match ClusterRecord::from_word(ctx, record)? {
        ClusterRecord::Handler(value) => value.previous(ctx),
        ClusterRecord::Restart(value) => value.previous(ctx),
    }
}

/// Read the depth of a handler-cluster record.
pub fn cluster_record_depth(ctx: &ThreadContext, record: Word) -> Result<i64, ObjectError> {
    match ClusterRecord::from_word(ctx, record)? {
        ClusterRecord::Handler(value) => value.depth(ctx),
        ClusterRecord::Restart(value) => value.depth(ctx),
    }
}

/// Compute the dynamic depth of a new handler-cluster record.
pub fn cluster_next_depth(ctx: &ThreadContext, previous: Word) -> Result<Word, ObjectError> {
    if previous == Word::NIL {
        return Ok(Word::fixnum(1));
    }
    Ok(Word::fixnum(cluster_record_depth(ctx, previous)? + 1))
}

/// Compute the dynamic depth of a new cleanup record.
pub fn cleanup_next_depth(ctx: &ThreadContext, previous: Word) -> Result<Word, ObjectError> {
    if previous == Word::NIL {
        return Ok(Word::fixnum(1));
    }
    Ok(Word::fixnum(
        CleanupRecord::from_word(previous).depth(ctx)? + 1,
    ))
}
