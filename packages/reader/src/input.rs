//! Character input abstraction for the reader.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word};

use crate::call::call_common_lisp;
use crate::error::ReadError;

/// A source of characters consumed by the reader.
///
/// `read` takes `&mut dyn CharSource`, so a string and a Lisp stream drive the
/// same reader. Implementations must honour the contract that
/// [`CharSource::unread_char`] receives only the most recently
/// [`CharSource::read_char`] character. Reading may run Lisp code and therefore
/// collect: callers must root every word they hold across a call.
pub trait CharSource {
    /// Read and consume the next character, or `None` at end of input.
    ///
    /// # Errors
    /// Returns the failure signalled by the underlying input.
    fn read_char(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<Option<char>, ReadError>;
    /// Peek at the next character without consuming it, or `None` at end of input.
    ///
    /// # Errors
    /// Returns the failure signalled by the underlying input.
    fn peek_char(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<Option<char>, ReadError>;
    /// Push a character back so the next `read_char` returns it.
    fn unread_char(&mut self, ch: char);
    /// The Lisp stream behind this source, if it is one.
    fn stream(&self) -> Option<Word> {
        None
    }
}

/// A [`CharSource`] over a Lisp input stream, read through `READ-CHAR` and
/// `PEEK-CHAR` so that every stream kind behaves as it does for Lisp code.
#[derive(Debug)]
pub struct LispStreamSource {
    stream: HeapRootedWord,
    pushed: Vec<char>,
}

impl LispStreamSource {
    /// Create a source over the stream (or stream designator) `stream`.
    ///
    /// # Errors
    /// Returns an object-layer failure when the stream cannot be rooted.
    pub fn new(ctx: &ThreadContext, stream: Word) -> Result<Self, ReadError> {
        Ok(Self {
            stream: HeapRootedWord::new(ctx, stream)?,
            pushed: Vec::new(),
        })
    }
}

fn input_character(word: Word) -> Result<Option<char>, ReadError> {
    if word == Word::NIL {
        return Ok(None);
    }
    word.as_character()
        .and_then(char::from_u32)
        .map(Some)
        .ok_or(ReadError::InvalidCharacter)
}

impl CharSource for LispStreamSource {
    fn read_char(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<Option<char>, ReadError> {
        if let Some(ch) = self.pushed.pop() {
            return Ok(Some(ch));
        }
        let arguments = [self.stream.get(), Word::NIL, Word::NIL];
        call_common_lisp(ctx, runtime, "READ-CHAR", &arguments).and_then(input_character)
    }

    fn peek_char(
        &mut self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<Option<char>, ReadError> {
        if let Some(&ch) = self.pushed.last() {
            return Ok(Some(ch));
        }
        let arguments = [Word::NIL, self.stream.get(), Word::NIL, Word::NIL];
        call_common_lisp(ctx, runtime, "PEEK-CHAR", &arguments).and_then(input_character)
    }

    fn unread_char(&mut self, ch: char) {
        self.pushed.push(ch);
    }

    fn stream(&self) -> Option<Word> {
        Some(self.stream.get())
    }
}

/// A [`CharSource`] over a borrowed string slice.
///
/// Characters are decoded as Unicode scalar values. `unread_char` stores the
/// character on an internal stack rather than assuming the source can rewind.
#[derive(Clone, Debug)]
pub struct StringSource<'a> {
    iter: std::iter::Peekable<std::str::Chars<'a>>,
    pushed: Vec<char>,
    position: usize,
}

impl<'a> StringSource<'a> {
    /// Create a source over `text`.
    #[must_use]
    pub fn new(text: &'a str) -> Self {
        Self {
            iter: text.chars().peekable(),
            pushed: Vec::new(),
            position: 0,
        }
    }

    /// Return the number of characters consumed from this source.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.position
    }
}

impl CharSource for StringSource<'_> {
    fn read_char(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
    ) -> Result<Option<char>, ReadError> {
        let Some(ch) = self.pushed.pop().or_else(|| self.iter.next()) else {
            return Ok(None);
        };
        self.position += 1;
        Ok(Some(ch))
    }

    fn peek_char(
        &mut self,
        _ctx: &mut ThreadContext,
        _runtime: &Runtime,
    ) -> Result<Option<char>, ReadError> {
        Ok(self
            .pushed
            .last()
            .copied()
            .or_else(|| self.iter.peek().copied()))
    }

    fn unread_char(&mut self, ch: char) {
        self.position = self.position.saturating_sub(1);
        self.pushed.push(ch);
    }
}
