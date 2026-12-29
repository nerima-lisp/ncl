use crate::{CLOSED, DATA, FILE_OUTPUT, POSITION, STRING_INPUT, STRING_OUTPUT};
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Package, Runtime, ThreadContext, Word,
    car, cdr, classify_object, make_cons, make_simple_vector, make_string, simple_vector_length,
    simple_vector_ref, simple_vector_set, string_length, string_ref, with_root,
};
use ncl_streams::{Stream, make_stream, stream_state};

mod adapters;
mod attributes;
mod builtins;
mod column;
mod composite;
mod gray;
mod input;
mod output;
mod sequence;
mod standard_input;
mod state;
mod string_buffer;

pub(crate) use adapters::*;
pub(crate) use attributes::*;
pub(crate) use builtins::*;
pub(crate) use column::*;
pub(crate) use composite::*;
pub(crate) use gray::*;
pub(crate) use input::*;
pub(crate) use output::*;
pub(crate) use sequence::*;
pub(crate) use standard_input::*;
pub(crate) use state::*;

/// The predefined Common Lisp class represented by a stream implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamClass {
    /// A stream implementation without a more specific class mapping.
    Generic,
    /// A file stream.
    File,
    /// A string stream.
    String,
    /// A two-way stream.
    TwoWay,
    /// A broadcast stream.
    Broadcast,
    /// An echo stream.
    Echo,
    /// A concatenated stream.
    Concatenated,
    /// A synonym stream.
    Synonym,
}

/// Classify a stream from its implementation state. Closing a stream keeps its class.
///
/// # Errors
/// Returns an object-layer error when the stream or its state is malformed.
pub fn stream_class(ctx: &ThreadContext, stream: Stream) -> Result<StreamClass, ObjectError> {
    let kind = opened_kind(ctx, stream_state(ctx, stream)?)?;
    Ok(match kind {
        StreamKind::StringInput | StreamKind::StringOutput => StreamClass::String,
        StreamKind::FileInput | StreamKind::FileOutput | StreamKind::FileIo => StreamClass::File,
        StreamKind::Data
        | StreamKind::Closed
        | StreamKind::StandardInput
        | StreamKind::StandardOutput
        | StreamKind::StandardError => StreamClass::Generic,
        StreamKind::StandardTwoWay | StreamKind::TwoWay => StreamClass::TwoWay,
        StreamKind::Broadcast => StreamClass::Broadcast,
        StreamKind::Echo => StreamClass::Echo,
        StreamKind::Concatenated => StreamClass::Concatenated,
        StreamKind::Synonym => StreamClass::Synonym,
    })
}

/// The tracked line positions of the output sinks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputLineStart {
    /// All tracked sinks agree on their position.
    Known(bool),
    /// At least one sink does not track its position.
    Untracked,
    /// Tracked sinks disagree on their positions.
    Disagree,
}

/// Determine the line positions of a stream's output sinks.
///
/// # Errors
/// Returns an object-layer error if the stream state is malformed or closed.
pub fn known_output_line_start(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    stream: Stream,
) -> Result<OutputLineStart, ObjectError> {
    let mut known = None;
    let mut untracked = false;
    let mut disagree = false;
    each_sink(ctx, runtime, stream, &mut |ctx, _, leaf| {
        if is_gray(ctx, leaf) || kind_of(ctx, leaf)? != StreamKind::StringOutput {
            untracked = true;
        } else {
            let line_start = string_output_at_line_start(ctx, leaf)?;
            disagree |= known.is_some_and(|previous| previous != line_start);
            known = Some(line_start);
        }
        Ok(())
    })?;
    Ok(if disagree {
        OutputLineStart::Disagree
    } else if untracked {
        OutputLineStart::Untracked
    } else if let Some(line_start) = known {
        OutputLineStart::Known(line_start)
    } else {
        OutputLineStart::Untracked
    })
}
