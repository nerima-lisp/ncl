//! Tests registration of standard-library crates and builtins.

#![expect(
    clippy::unwrap_used,
    reason = "the fixtures unwrap setup and registration errors to fail immediately"
)]

use ncl_object::{FunctionObject, ObjectError, Runtime, StorageCondition, ThreadContext, Word};

#[test]
fn register_all_registers_clos() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();

    ncl_stdlib::register_all(&mut ctx, &runtime).unwrap();

    assert!(runtime.class(&mut ctx, "CLASS").is_some());
    assert!(runtime.function(&mut ctx, "COMMON-LISP", "FLOOR").is_some());
}

#[test]
fn register_all_exports_object_gc_functions_through_sb_ext() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_object::register(&mut ctx, &runtime).unwrap();

    ncl_stdlib::register_all(&mut ctx, &runtime).unwrap();

    assert_eq!(
        runtime.function(&mut ctx, "SB-EXT", "GC"),
        runtime.function(&mut ctx, "NCL-GC", "GC")
    );
}

#[test]
fn register_all_registers_hash_arrays() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();

    ncl_stdlib::register_all(&mut ctx, &runtime).unwrap();

    assert!(
        runtime
            .function(&mut ctx, "COMMON-LISP", "MAKE-ARRAY")
            .is_some()
    );
    assert!(
        runtime
            .function(&mut ctx, "COMMON-LISP", "MAKE-HASH-TABLE")
            .is_some()
    );

    let array_runtime = Runtime::new().unwrap();
    let mut array_ctx = ThreadContext::new();
    array_ctx.register(&array_runtime).unwrap();
    assert!(
        array_runtime
            .register_layout(
                ncl_object::widetag::HASH_TABLE,
                ncl_object::ReferenceLayout {
                    reference_words: Vec::new(),
                    boxed_from: None,
                },
            )
            .is_err()
    );
    array_runtime
        .register_layout(
            ncl_object::widetag::SPECIALIZED_ARRAY,
            ncl_object::ReferenceLayout {
                reference_words: Vec::new(),
                boxed_from: None,
            },
        )
        .unwrap();
    assert!(matches!(
        ncl_stdlib::register_all(&mut array_ctx, &array_runtime),
        Err(ncl_object::ObjectError::Layout)
    ));

    let context_runtime = Runtime::new().unwrap();
    let mut unregistered_ctx = ThreadContext::new();
    assert!(matches!(
        ncl_stdlib::register_all(&mut unregistered_ctx, &context_runtime),
        Err(ncl_object::ObjectError::TypeError)
    ));
}

#[test]
fn register_all_registers_strings() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_stdlib::register_all(&mut ctx, &runtime).unwrap();
    assert!(runtime.function(&mut ctx, "COMMON-LISP", "CHAR").is_some());
    assert!(
        runtime
            .function(&mut ctx, "COMMON-LISP", "STRING=")
            .is_some()
    );
}

#[test]
fn register_all_registers_callable_printer_and_format_builtins() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_stdlib::register_all(&mut ctx, &runtime).unwrap();
    for name in ["PRINC", "PRIN1", "PRINT", "FORMAT"] {
        let function = runtime
            .function(&mut ctx, "COMMON-LISP", name)
            .and_then(|word| ncl_object::FunctionObject::try_from(word).ok());
        assert!(function.is_some(), "{name} must be callable");
    }

    let car_word = runtime.function(&mut ctx, "COMMON-LISP", "CAR").unwrap();
    let cons_word = runtime.function(&mut ctx, "COMMON-LISP", "CONS").unwrap();
    let car = FunctionObject::try_from(car_word).unwrap();
    let cons = FunctionObject::try_from(cons_word).unwrap();
    let first = Word::fixnum(17);
    let second = Word::fixnum(23);
    let pair = runtime
        .call_builtin(&mut ctx, cons, &[first, second])
        .unwrap();
    assert_eq!(runtime.call_builtin(&mut ctx, car, &[pair]).unwrap(), first);
    assert_eq!(ncl_object::cdr(&ctx, pair).unwrap(), second);
}

/// Fail one allocation of the registration after `count` successful ones, and
/// tell which of three functions, in registration order, exist afterwards.
fn register_all_failing_after(count: usize) -> (Result<(), ObjectError>, [bool; 3]) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)
        .unwrap();
    let result = ncl_stdlib::register_all(&mut ctx, &runtime);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .unwrap();
    let registered = [
        ("NCL-MOP", "%CLOSE-DEFAULT"),
        ("NCL-MOP", "%OUTPUT-STREAM-P-DEFAULT"),
        ("COMMON-LISP", "PATHNAMEP"),
    ]
    .map(|(package, name)| runtime.function(&mut ctx, package, name).is_some());
    (result, registered)
}

#[test]
fn register_all_stops_when_a_stream_generic_function_cannot_be_made() {
    // More allocations than the whole registration makes.
    const NEVER: usize = 1 << 20;
    assert_eq!(register_all_failing_after(NEVER), (Ok(()), [true; 3]));

    // Find the first allocation after the default method of `CLOSE`, the first
    // of the stream generic functions, was registered.
    let (mut before, mut after) = (0, NEVER);
    while after - before > 1 {
        let middle = usize::midpoint(before, after);
        let (_, [close_default, ..]) = register_all_failing_after(middle);
        if close_default {
            after = middle;
        } else {
            before = middle;
        }
    }
    assert_eq!(
        register_all_failing_after(after),
        (
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded)),
            [true, false, false]
        )
    );
}
