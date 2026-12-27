//! Text with layout operators, built outside a Lisp stream.

use ncl_object::{HeapRootedWord, ObjectError, Runtime, SizeLimit, ThreadContext, Word};

#[cfg(test)]
use super::layout::layout;
use super::layout::{Event, Limits, layout_within};
use super::{FRAMES, Frame, is_recording, record, write_text};
use crate::array::string_characters;
use crate::builtins::call_builtin;

/// Text with the layout operators that apply inside it.
///
/// The operators are ordered by offset, and the prefix of a logical block
/// directly follows the [`Event::Open`] that announces it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LayoutText {
    characters: Vec<char>,
    events: Vec<(usize, Event)>,
}

impl LayoutText {
    /// Return an empty text.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            characters: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Return the characters without the operators.
    #[must_use]
    pub fn characters(&self) -> &[char] {
        &self.characters
    }

    /// Append one character.
    pub fn push_char(&mut self, character: char) {
        self.characters.push(character);
    }

    /// Append one layout operator, which applies before the next character.
    pub fn push_event(&mut self, event: Event) {
        self.events.push((self.characters.len(), event));
    }

    /// Append `other` with its operators.
    pub fn append(&mut self, other: Self) {
        let base = self.characters.len();
        self.characters.extend(other.characters);
        self.events.extend(
            other
                .events
                .into_iter()
                .map(|(offset, event)| (base + offset, event)),
        );
    }

    /// Replace each character by the text `convert` returns for it, called in
    /// order, and keep every operator between the same characters.
    #[must_use]
    pub fn map_characters(&self, mut convert: impl FnMut(char) -> String) -> Self {
        let mut characters = Vec::with_capacity(self.characters.len());
        let mut offsets = Vec::with_capacity(self.characters.len());
        for character in &self.characters {
            offsets.push(characters.len());
            characters.extend(convert(*character).chars());
        }
        let offset = |old: usize| offsets.get(old).copied().unwrap_or(characters.len());
        let events = self
            .events
            .iter()
            .map(|(old, event)| {
                let start = offset(*old);
                let event = if let Event::Open { prefix, per_line } = event {
                    let end = offset(old + prefix);
                    let converted = characters.get(start..end).unwrap_or_default();
                    Event::Open {
                        prefix: converted.len(),
                        per_line: per_line.as_ref().map(|_| converted.iter().collect()),
                    }
                } else {
                    event.clone()
                };
                (start, event)
            })
            .collect();
        Self { characters, events }
    }

    /// [`Self::lay_out_within`] for text whose blanks fit any heap.
    #[cfg(test)]
    #[must_use]
    pub fn lay_out(&self, limits: Limits, column: usize) -> String {
        layout(&self.characters, &self.events, limits, column)
    }

    /// Break the lines within `limits`; the text starts at `column`.
    ///
    /// # Errors
    ///
    /// Returns a storage error when the result does not fit `room`.
    pub fn lay_out_within(
        &self,
        limits: Limits,
        column: usize,
        room: SizeLimit,
    ) -> Result<String, ObjectError> {
        layout_within(&self.characters, &self.events, limits, column, room)
    }
}

/// Run `body` on a fresh string output stream and return what it writes there
/// with its result.
///
/// When `layout` is true the text keeps the layout operators that `body`
/// applies to the stream; otherwise they have their usual effect.
///
/// # Errors
///
/// Returns the [`ObjectError`] of `body` or of the stream.
pub fn capture_output<T>(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    layout: bool,
    body: impl FnOnce(&mut ThreadContext, &HeapRootedWord) -> Result<T, ObjectError>,
) -> Result<(LayoutText, T), ObjectError> {
    let stream: Word = call_builtin(ctx, runtime, "MAKE-STRING-OUTPUT-STREAM", &[])?;
    let stream = HeapRootedWord::new(ctx, stream)?;
    let frame = Frame {
        buffer: HeapRootedWord::new(ctx, stream.get())?,
        list: None,
        count: 0,
        events: layout.then(Vec::new),
    };
    FRAMES.with(|frames| frames.borrow_mut().push(frame));
    let result = body(ctx, &stream);
    let events = FRAMES
        .with(|frames| frames.borrow_mut().pop())
        .and_then(|frame| frame.events)
        .unwrap_or_default();
    let result = result?;
    let string = call_builtin(ctx, runtime, "GET-OUTPUT-STREAM-STRING", &[stream.get()])?;
    let characters = string_characters(ctx, string)?;
    Ok((LayoutText { characters, events }, result))
}

/// Return whether `stream` collects the output of a pretty-printed logical
/// block, so that [`write_layout`] can hand it layout operators.
#[must_use]
pub fn records_layout(stream: &HeapRootedWord) -> bool {
    is_recording(stream.get())
}

/// Write `text` to `stream` and record its operators in the logical block that
/// `stream` belongs to. The operators have no effect on any other stream.
///
/// # Errors
///
/// Returns an [`ObjectError`] when the stream rejects the output.
pub fn write_layout(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: &HeapRootedWord,
    text: &LayoutText,
) -> Result<(), ObjectError> {
    let mut start = 0;
    for (offset, event) in &text.events {
        write_range(ctx, runtime, stream, text, start, *offset)?;
        record(ctx, runtime, stream.get(), event.clone())?;
        start = *offset;
    }
    write_range(ctx, runtime, stream, text, start, text.characters.len())
}

fn write_range(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: &HeapRootedWord,
    text: &LayoutText,
    start: usize,
    end: usize,
) -> Result<(), ObjectError> {
    let characters = text.characters.get(start..end).unwrap_or_default();
    write_text(ctx, runtime, stream, &characters.iter().collect::<String>())
}

#[cfg(test)]
mod tests;
