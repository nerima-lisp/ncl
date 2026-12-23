//! Reading a symbol of `NCL-GRAY` evaluates the definitions of that package first.
#![expect(clippy::panic, reason = "Tests assert on reader behavior.")]

use ncl_object::{
    BuiltinArgs, FindStatus, LoadPort, MultipleValues, ObjectError, Package, Runtime,
    ThreadContext, Word, car, cdr, string_length, string_ref, symbol_package,
};
use ncl_reader::{ReadError, ReadOptions, read_from_string};
use std::sync::atomic::{AtomicBool, Ordering};

/// Stands in for the evaluator: defines one symbol, then moves every movable object.
#[derive(Debug)]
struct CollectingPort {
    fail_next: AtomicBool,
}

impl LoadPort for CollectingPort {
    fn load(
        &self,
        _: &mut ThreadContext,
        _: &Runtime,
        _: &BuiltinArgs<'_>,
        _: &mut MultipleValues,
    ) -> Result<Word, ObjectError> {
        Err(ObjectError::Layout)
    }

    fn load_gray_protocol(
        &self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
    ) -> Result<(), ObjectError> {
        if self.fail_next.swap(false, Ordering::Relaxed) {
            return Err(ObjectError::ControlError);
        }
        let options = ReadOptions::standard(ctx, runtime).map_err(|_| ObjectError::Layout)?;
        read_from_string(ctx, runtime, "ncl-gray::probe", &options)
            .map_err(|_| ObjectError::Layout)?;
        ctx.collect(true)
    }
}

fn start(fail_next: bool) -> (Runtime, ThreadContext, ReadOptions) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    for name in ["NCL-GRAY", "COMMON-LISP-USER"] {
        runtime
            .ensure_package(&mut ctx, name)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
    }
    runtime.set_load_port(Box::new(CollectingPort {
        fail_next: AtomicBool::new(fail_next),
    }));
    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
    ctx.set_strict_forwarding(true);
    ctx.thread_access().set_conservative_scan_for_test(false);
    let options = ReadOptions::standard(&mut ctx, &runtime)
        .unwrap_or_else(|error| panic!("options: {error:?}"));
    (runtime, ctx, options)
}

fn gray_package(ctx: &ThreadContext, runtime: &Runtime) -> Package {
    Package::from_word(
        runtime
            .find_package(ctx, "NCL-GRAY")
            .unwrap_or_else(|| panic!("NCL-GRAY is missing")),
    )
}

#[test]
fn other_symbols_leave_the_definitions_unloaded() {
    let (runtime, mut ctx, options) = start(false);
    read_from_string(
        &mut ctx,
        &runtime,
        "(foo :ncl-gray \"ncl-gray:x\")",
        &options,
    )
    .unwrap_or_else(|error| panic!("read: {error}"));
    assert!(runtime.gray_protocol_unloaded());
}

#[test]
fn a_form_read_across_the_evaluation_keeps_its_parts() {
    let (runtime, mut ctx, options) = start(false);
    let form = read_from_string(&mut ctx, &runtime, "(\"kept\" ncl-gray:probe)", &options)
        .unwrap_or_else(|error| panic!("read: {error}"))
        .unwrap_or_else(|| panic!("no form"));

    assert!(!runtime.gray_protocol_unloaded());
    let text = car(&ctx, form).unwrap_or_else(|error| panic!("text: {error:?}"));
    assert_eq!(string_length(&ctx, text), Ok(4));
    assert_eq!(string_ref(&ctx, text, 3), Ok('t'));
    let symbol = cdr(&ctx, form)
        .and_then(|rest| car(&ctx, rest))
        .unwrap_or_else(|error| panic!("symbol: {error:?}"));
    let gray = gray_package(&ctx, &runtime);
    assert_eq!(symbol_package(&ctx, symbol), Ok(gray.as_word()));
    assert_eq!(
        gray.find_symbol_by_name(&mut ctx, "PROBE"),
        Ok(Some((symbol, FindStatus::Internal)))
    );
}

#[test]
fn an_unqualified_symbol_in_the_package_evaluates_the_definitions() {
    let (runtime, mut ctx, mut options) = start(false);
    options
        .set_current_package("NCL-GRAY")
        .unwrap_or_else(|error| panic!("package: {error}"));
    read_from_string(&mut ctx, &runtime, "probe", &options)
        .unwrap_or_else(|error| panic!("read: {error}"));
    assert!(!runtime.gray_protocol_unloaded());
}

#[test]
fn a_failed_evaluation_fails_the_read_and_the_next_read_tries_again() {
    let (runtime, mut ctx, options) = start(true);
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "ncl-gray:probe", &options),
        Err(ReadError::Object(ObjectError::ControlError))
    ));
    read_from_string(&mut ctx, &runtime, "ncl-gray:probe", &options)
        .unwrap_or_else(|error| panic!("read: {error}"));
    assert!(!runtime.gray_protocol_unloaded());
}

#[test]
fn a_rejected_token_leaves_the_definitions_unloaded() {
    for source in ["no-such-package:probe", "|probe"] {
        let (runtime, mut ctx, options) = start(false);
        assert!(
            read_from_string(&mut ctx, &runtime, source, &options).is_err(),
            "{source}"
        );
        assert!(runtime.gray_protocol_unloaded(), "{source}");
    }
}
