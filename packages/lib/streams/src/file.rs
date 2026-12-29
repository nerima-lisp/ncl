use crate::character::{
    StreamKind, ensure_open, position, set_position, state_kind, stream_from_args,
};
use crate::{CLOSED, DATA, POSITION};
use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object, simple_vector_ref, simple_vector_set,
};
use ncl_streams::{Stream, stream_external_format, stream_state};

mod adapters;
mod core;
mod element;
mod handles;
mod io;
mod predicates;

pub(crate) use adapters::*;
pub use adapters::{open_adapter, open_file};
pub(crate) use core::*;
pub(crate) use element::*;
pub(crate) use io::*;
pub(crate) use predicates::*;
