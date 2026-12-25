//! A failed allocation while building a `#(...)` or `#nA` array reaches the caller of `read`.

use ncl_object::{ObjectError, Runtime, ThreadContext};
use ncl_reader::{ReadError, ReadOptions, StringSource, read};

/// Bounds every sweep; reading these arrays allocates far less.
const ALLOCATION_LIMIT: usize = 256;

/// Read `text` in a fresh runtime with its allocation `count` failing.
fn read_failing_at(text: &str, count: usize) -> Result<bool, ReadError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let options = ReadOptions::standard(&mut ctx, &runtime)?;
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)
        .map_err(ObjectError::Storage)?;
    let result = read(&mut ctx, &runtime, &mut StringSource::new(text), &options);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .map_err(ObjectError::Storage)?;
    result.map(|form| form.is_some())
}

#[test]
fn array_syntax_reports_each_failed_allocation() {
    for text in ["#(1 2)", "#2a((1 2))"] {
        let failures =
            (0..ALLOCATION_LIMIT).position(|count| read_failing_at(text, count) == Ok(true));
        assert!(
            failures.is_some_and(|count| count > 0),
            "{text}: {failures:?}"
        );
    }
}
