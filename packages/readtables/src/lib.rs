//! CLHS readtable objects and their syntax state.

mod readtable;

pub use readtable::{
    Readtable, SYNTAX_WHITESPACE, has_whitespace_syntax, make_readtable, readtable_case,
    readtable_dispatch, readtable_slot, readtable_syntax,
};
