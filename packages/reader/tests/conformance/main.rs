//! Reader behavior required by the standard and exercised by the reader chapter
//! of ansi-test, read under GC stress so that every word held across an
//! allocation must be rooted.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "Tests assert on reader results."
)]

mod backquotes;
mod conditions;
mod dispatch;
mod failing_streams;
mod features;
mod labels;
mod numbers;
mod structures;
mod support;
mod suppressed;
mod tokens;
