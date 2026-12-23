//! Readtables: syntax tables, dispatch tables, and case modes.

use ncl_object::{
    ObjectError, ObjectRef, Runtime, ThreadContext, Word, classify_object, make_simple_vector,
    pop_root, push_root, simple_vector_ref,
};
use ncl_readtables::{
    Readtable as ObjectReadtable, make_readtable, readtable_case as object_readtable_case,
    readtable_dispatch, readtable_syntax,
};

use crate::error::ReadError;

/// Number of entries in a syntax or dispatch table (one per base character).
pub(crate) const TABLE_SIZE: usize = 256;
const TABLE_SIZE_U32: u32 = 256;

/// Fixnum encoding of the [`ReadtableCase::Upcase`] mode.
const CASE_UPCASE: i64 = 0;
/// Fixnum encoding of the [`ReadtableCase::Downcase`] mode.
const CASE_DOWNCASE: i64 = 1;
/// Fixnum encoding of the [`ReadtableCase::Preserve`] mode.
const CASE_PRESERVE: i64 = 2;
/// Fixnum encoding of the [`ReadtableCase::Invert`] mode.
const CASE_INVERT: i64 = 3;

/// Fixnum encoding of a constituent syntax entry.
pub(crate) const SYNTAX_CONSTITUENT: i64 = 0;
/// Fixnum encoding of a whitespace syntax entry.
const SYNTAX_WHITESPACE: i64 = 1;
/// Offset of a standard macro entry: the fixnum is this plus the code of the
/// standard character whose behaviour it has, so a copied entry keeps it.
const SYNTAX_STANDARD_MACRO: i64 = 0x100;
/// Fixnum encoding of a single-escape entry (`\`).
const SYNTAX_SINGLE_ESCAPE: i64 = 4;
/// Fixnum encoding of a multiple-escape entry (`|`).
const SYNTAX_MULTIPLE_ESCAPE: i64 = 5;

/// How a readtable case-folds symbol names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ReadtableCase {
    /// Uppercase every unescaped constituent (`*readtable*` default).
    Upcase,
    /// Lowercase every unescaped constituent.
    Downcase,
    /// Preserve the case of every unescaped constituent.
    Preserve,
    /// Invert the case of every unescaped constituent.
    Invert,
}

/// How a character behaves inside a readtable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SyntaxKind {
    /// Part of a symbol or number token.
    Constituent,
    /// Separates tokens and is ignored.
    Whitespace,
    /// A macro character that terminates a token.
    TerminatingMacro,
    /// A macro character that does not terminate a token.
    NonTerminatingMacro,
    /// The single-escape character (`\`).
    SingleEscape,
    /// The multiple-escape character (`|`).
    MultipleEscape,
    /// A character with no defined syntax.
    Invalid,
    /// A user-installed macro character and its termination behavior.
    CustomMacro(CustomMacroKind),
}

/// Whether an installed reader macro terminates a token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CustomMacroKind {
    /// The macro terminates a preceding token.
    Terminating,
    /// The macro may occur within a token.
    NonTerminating,
}

/// A Common Lisp readtable: a syntax table, a dispatch table, and a case mode.
///
/// The type wraps the `ncl_object` readtable descriptor. The syntax and
/// dispatch tables are 256-entry simple vectors indexed by character code;
/// characters above 255 are treated as constituents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Readtable {
    object: ObjectReadtable,
}

impl Readtable {
    /// The underlying `ncl_object` readtable word.
    #[must_use]
    pub const fn object(self) -> ObjectReadtable {
        self.object
    }

    /// Wrap an `ncl_object` readtable descriptor.
    #[must_use]
    pub const fn from_object(object: ObjectReadtable) -> Self {
        Self { object }
    }

    /// Wrap a word the caller already knows to be a readtable.
    #[must_use]
    pub(crate) const fn from_word(word: Word) -> Self {
        Self::from_object(ObjectReadtable::from_word(word))
    }

    /// The readtable case mode.
    ///
    /// # Errors
    /// Returns [`ReadError::Object`] when the case slot is malformed.
    pub fn case_mode(&self, ctx: &ThreadContext) -> Result<ReadtableCase, ReadError> {
        let word = object_readtable_case(ctx, self.object)?;
        let code = word
            .as_fixnum()
            .ok_or_else(|| ReadError::InvalidNumber(format!("{word:?}")))?;
        match code {
            CASE_UPCASE => Ok(ReadtableCase::Upcase),
            CASE_DOWNCASE => Ok(ReadtableCase::Downcase),
            CASE_PRESERVE => Ok(ReadtableCase::Preserve),
            CASE_INVERT => Ok(ReadtableCase::Invert),
            _ => Err(ReadError::InvalidNumber(format!("{word:?}"))),
        }
    }

    /// The syntax table word (a 256-entry simple vector).
    ///
    /// # Errors
    /// Returns an object-layer failure when the table is malformed.
    pub fn syntax_table(&self, ctx: &ThreadContext) -> Result<Word, ReadError> {
        Ok(readtable_syntax(ctx, self.object)?)
    }

    /// The dispatch table word (a 256-entry simple vector).
    ///
    /// # Errors
    /// Returns an object-layer failure when the table is malformed.
    pub fn dispatch_table(&self, ctx: &ThreadContext) -> Result<Word, ReadError> {
        Ok(readtable_dispatch(ctx, self.object)?)
    }
}

impl From<Readtable> for ObjectReadtable {
    fn from(value: Readtable) -> Self {
        value.object
    }
}

impl From<ObjectReadtable> for Readtable {
    fn from(object: ObjectReadtable) -> Self {
        Self { object }
    }
}

/// Build the standard readtable.
///
/// The standard readtable is case-insensitive with `:upcase` mode, uses `\`
/// and `|` as escapes, `(` `)` `'` `` ` `` `,` `"` `;` as terminating macro
/// characters, `#` as the non-terminating dispatch macro character, and space,
/// tab, newline, return, and form feed as whitespace.
///
/// # Errors
/// Returns an object-layer failure when allocation fails.
pub fn standard_readtable(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Readtable, ReadError> {
    standard_readtable_object(ctx, runtime).map_err(ReadError::from)
}

pub fn standard_readtable_object(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<Readtable, ObjectError> {
    let mut syntax = [Word::fixnum(SYNTAX_CONSTITUENT); TABLE_SIZE];
    for ch in [' ', '\t', '\n', '\r', '\u{0c}'] {
        if let Some(index) = table_index(ch)
            && let Some(slot) = syntax.get_mut(index)
        {
            *slot = Word::fixnum(SYNTAX_WHITESPACE);
        }
    }
    let macro_characters = ['(', ')', '\'', '`', ',', '"', ';', '#'];
    for ch in macro_characters {
        if let Some(index) = table_index(ch)
            && let Some(slot) = syntax.get_mut(index)
        {
            *slot = Word::fixnum(SYNTAX_STANDARD_MACRO + i64::from(u32::from(ch)));
        }
    }
    let escapes = [('\\', SYNTAX_SINGLE_ESCAPE), ('|', SYNTAX_MULTIPLE_ESCAPE)];
    for (ch, value) in escapes {
        if let Some(index) = table_index(ch)
            && let Some(slot) = syntax.get_mut(index)
        {
            *slot = Word::fixnum(value);
        }
    }

    let mut syntax_word = make_simple_vector(ctx, runtime, &syntax)?;
    let syntax_token = push_root(ctx, &mut syntax_word);
    let dispatch = [Word::NIL; TABLE_SIZE];
    let mut dispatch_word = make_simple_vector(ctx, runtime, &dispatch)?;
    let dispatch_token = push_root(ctx, &mut dispatch_word);
    let result = make_readtable(
        ctx,
        runtime,
        syntax_word,
        dispatch_word,
        Word::fixnum(CASE_UPCASE),
    );
    let _ = pop_root(ctx, dispatch_token);
    let _ = pop_root(ctx, syntax_token);
    let object = result?;
    Ok(Readtable::from_object(object))
}

/// The standard macro character a fixnum syntax entry stands for.
pub(crate) fn standard_origin(entry: i64) -> Option<char> {
    let code = entry.checked_sub(SYNTAX_STANDARD_MACRO)?;
    u32::try_from(code)
        .ok()
        .filter(|&code| code < TABLE_SIZE_U32)
        .and_then(char::from_u32)
}

pub(crate) fn table_index(ch: char) -> Option<usize> {
    let code = u32::from(ch);
    if code < TABLE_SIZE_U32 {
        usize::try_from(code).ok()
    } else {
        None
    }
}

/// Classify a character's syntax within a readtable.
pub fn syntax_kind(
    ctx: &ThreadContext,
    readtable: Readtable,
    ch: char,
) -> Result<SyntaxKind, ReadError> {
    let Some(index) = table_index(ch) else {
        return Ok(SyntaxKind::Constituent);
    };
    let entry = simple_vector_ref(ctx, readtable.syntax_table(ctx)?, index)?;
    Ok(classify_entry(ctx, entry))
}

/// Classify a raw syntax-table entry word.
fn classify_entry(ctx: &ThreadContext, entry: Word) -> SyntaxKind {
    if let Some(kind) = entry.as_fixnum() {
        return match kind {
            SYNTAX_CONSTITUENT => SyntaxKind::Constituent,
            SYNTAX_WHITESPACE => SyntaxKind::Whitespace,
            SYNTAX_SINGLE_ESCAPE => SyntaxKind::SingleEscape,
            SYNTAX_MULTIPLE_ESCAPE => SyntaxKind::MultipleEscape,
            code => match standard_origin(code) {
                Some('#') => SyntaxKind::NonTerminatingMacro,
                Some(_) => SyntaxKind::TerminatingMacro,
                None => SyntaxKind::Invalid,
            },
        };
    }
    if entry.is_cons() {
        let terminating = ncl_object::cdr(ctx, entry).ok() == Some(Word::NIL);
        return SyntaxKind::CustomMacro(if terminating {
            CustomMacroKind::Terminating
        } else {
            CustomMacroKind::NonTerminating
        });
    }
    SyntaxKind::Invalid
}

/// Return the readtable case mode of `readtable`.
///
/// # Errors
/// Returns a malformed-case error.
pub fn readtable_case(
    ctx: &ThreadContext,
    readtable: Readtable,
) -> Result<ReadtableCase, ReadError> {
    readtable.case_mode(ctx)
}

/// Whether `word` is a readtable object.
#[must_use]
pub fn readtablep(ctx: &ThreadContext, word: Word) -> bool {
    matches!(classify_object(ctx, word), ObjectRef::Readtable(_))
}

/// Convert a raw `Word` back into a [`Readtable`], failing for other objects.
pub fn readtable_from_word(word: Word) -> Result<Readtable, ReadError> {
    if word == Word::NIL {
        return Err(ReadError::Object(ObjectError::TypeError));
    }
    Ok(Readtable::from_object(ObjectReadtable::from_word(word)))
}
