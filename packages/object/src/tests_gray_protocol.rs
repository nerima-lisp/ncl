use super::LoadPort;
use crate::{BuiltinArgs, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Counts evaluations, fails the first `failures` of them, and re-enters like the definitions do.
#[derive(Debug)]
struct CountingPort {
    evaluations: Arc<AtomicUsize>,
    failures: usize,
}

impl LoadPort for CountingPort {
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
        let earlier = self.evaluations.fetch_add(1, Ordering::Relaxed);
        assert!(!runtime.gray_protocol_unloaded());
        runtime.load_gray_protocol(ctx)?;
        if earlier < self.failures {
            Err(ObjectError::ControlError)
        } else {
            Ok(())
        }
    }
}

fn start(failures: usize) -> (Runtime, ThreadContext, Arc<AtomicUsize>) {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    let evaluations = Arc::new(AtomicUsize::new(0));
    runtime.set_load_port(Box::new(CountingPort {
        evaluations: Arc::clone(&evaluations),
        failures,
    }));
    (runtime, ctx, evaluations)
}

fn activate_evaluator(ctx: &mut ThreadContext) {
    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
}

fn package(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Package {
    Package::from_word(
        runtime
            .ensure_package(ctx, name)
            .unwrap_or_else(|error| panic!("{name}: {error:?}")),
    )
}

#[test]
fn a_runtime_without_a_load_port_has_nothing_to_load() {
    let runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error:?}"));
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)
        .unwrap_or_else(|error| panic!("register: {error:?}"));
    activate_evaluator(&mut ctx);
    let gray = package(&mut ctx, &runtime, "NCL-GRAY");

    assert_eq!(runtime.awaits_gray_protocol(&ctx, gray), Ok(false));
    assert_eq!(runtime.load_gray_protocol(&mut ctx), Ok(()));
}

#[test]
fn definitions_wait_for_an_active_evaluator() {
    let (runtime, mut ctx, evaluations) = start(0);

    assert_eq!(runtime.load_gray_protocol(&mut ctx), Ok(()));
    assert!(runtime.gray_protocol_unloaded());
    assert_eq!(evaluations.load(Ordering::Relaxed), 0);
}

#[test]
fn definitions_are_evaluated_once_and_only_for_their_package() {
    let (runtime, mut ctx, evaluations) = start(0);
    activate_evaluator(&mut ctx);
    let gray = package(&mut ctx, &runtime, "NCL-GRAY");
    let other = package(&mut ctx, &runtime, "NCL-GRAZ");

    assert_eq!(runtime.awaits_gray_protocol(&ctx, other), Ok(false));
    assert_eq!(runtime.awaits_gray_protocol(&ctx, gray), Ok(true));
    assert_eq!(runtime.load_gray_protocol(&mut ctx), Ok(()));
    assert_eq!(runtime.load_gray_protocol(&mut ctx), Ok(()));
    assert_eq!(runtime.awaits_gray_protocol(&ctx, gray), Ok(false));
    assert_eq!(evaluations.load(Ordering::Relaxed), 1);
}

#[test]
fn a_failed_evaluation_is_reported_and_tried_again_on_the_next_use() {
    let (runtime, mut ctx, evaluations) = start(1);
    activate_evaluator(&mut ctx);

    assert_eq!(
        runtime.load_gray_protocol(&mut ctx),
        Err(ObjectError::ControlError)
    );
    assert!(runtime.gray_protocol_unloaded());
    assert_eq!(runtime.load_gray_protocol(&mut ctx), Ok(()));
    assert!(!runtime.gray_protocol_unloaded());
    assert_eq!(evaluations.load(Ordering::Relaxed), 2);
}
