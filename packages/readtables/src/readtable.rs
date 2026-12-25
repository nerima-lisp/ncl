use ncl_object::{
    ObjectError, Runtime, ThreadContext, Word, allocate, get, put, readtable_offset,
    simple_vector_length, simple_vector_ref, widetag, with_roots,
};

/// Fixnum encoding of a whitespace entry in a readtable syntax table.
pub const SYNTAX_WHITESPACE: i64 = 1;

/// A typed handle to a Lisp readtable object.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Readtable(Word);

impl Readtable {
    /// Construct a readtable handle from its tagged word.
    #[must_use]
    pub const fn from_word(value: Word) -> Self {
        Self(value)
    }

    /// Return the tagged word represented by this handle.
    #[must_use]
    pub const fn as_word(self) -> Word {
        self.0
    }
}

impl From<Readtable> for Word {
    fn from(value: Readtable) -> Self {
        value.0
    }
}

/// Allocate a readtable descriptor.
///
/// # Errors
/// Returns an error when allocation fails.
pub fn make_readtable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    syntax: Word,
    dispatch: Word,
    case_mode: Word,
) -> Result<Readtable, ObjectError> {
    with_roots(ctx, &[syntax, dispatch, case_mode], |ctx, values| {
        let object = allocate(ctx, runtime, widetag::READTABLE, 3)?;
        for (i, v) in values.iter().copied().enumerate() {
            put(ctx, object, i, *v)?;
        }
        Ok(Readtable::from_word(object))
    })
}
/// Read a raw readtable slot.
///
/// # Errors
/// Returns an error when the object or slot is invalid.
pub fn readtable_slot(
    ctx: &ThreadContext,
    object: Readtable,
    slot: usize,
) -> Result<Word, ObjectError> {
    get(ctx, object.into(), widetag::READTABLE, slot)
}

macro_rules! readtable_accessor {
    ($name:ident, $slot:expr, $doc:literal) => {
        #[doc = $doc]
        ///
        /// # Errors
        /// Returns an error when the object is not a readtable.
        pub fn $name(ctx: &ThreadContext, object: Readtable) -> Result<Word, ObjectError> {
            readtable_slot(ctx, object, $slot)
        }
    };
}
readtable_accessor!(
    readtable_syntax,
    readtable_offset::SYNTAX,
    "Read a readtable syntax table."
);
readtable_accessor!(
    readtable_dispatch,
    readtable_offset::DISPATCH,
    "Read a readtable dispatch table."
);
readtable_accessor!(
    readtable_case,
    readtable_offset::CASE,
    "Read a readtable case mode."
);

/// Whether `character` has whitespace syntax in `object`. A character past the end of the syntax
/// table is a constituent.
///
/// # Errors
/// Returns an error when the object is not a readtable or its syntax table is malformed.
pub fn has_whitespace_syntax(
    ctx: &ThreadContext,
    object: Readtable,
    character: char,
) -> Result<bool, ObjectError> {
    let syntax = readtable_syntax(ctx, object)?;
    let index = usize::try_from(u32::from(character)).map_err(|_| ObjectError::Layout)?;
    if index >= simple_vector_length(ctx, syntax)? {
        return Ok(false);
    }
    let entry = simple_vector_ref(ctx, syntax, index)?;
    Ok(entry.as_fixnum() == Some(SYNTAX_WHITESPACE))
}
