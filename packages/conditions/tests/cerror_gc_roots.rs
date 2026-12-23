//! `CERROR` must not keep a value across an allocation without a root.

use ncl_conditions::{
    ConditionError, cerror, condition_class, find_restart, make_condition, push_handler,
};
use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_string};

/// Set when the handler was given the condition that is still alive.
static EXPECTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static CONDITION: std::cell::RefCell<Option<HeapRootedWord>> =
        const { std::cell::RefCell::new(None) };
}

fn declining_handler(
    _runtime: std::ptr::NonNull<()>,
    ctx: &mut ThreadContext,
    _handler: Word,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let expected = CONDITION.with_borrow(|slot| slot.as_ref().map(HeapRootedWord::get));
    EXPECTED.store(
        arguments.first().copied() == expected,
        std::sync::atomic::Ordering::Relaxed,
    );
    ctx.collect(true)?;
    Ok(Word::NIL)
}

#[test]
fn cerror_reads_its_condition_and_restart_again_after_allocating() -> Result<(), ConditionError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_conditions::register(&runtime)?;
    ctx.set_evaluator_runtime(std::ptr::NonNull::<()>::dangling().as_ptr());
    ctx.set_condition_handler_invoker(declining_handler);
    let class =
        condition_class(&mut ctx, &runtime, "ERROR").ok_or(ConditionError::NotACondition)?;
    push_handler(&mut ctx, &runtime, class, Word::fixnum(1))?;
    let class =
        condition_class(&mut ctx, &runtime, "SIMPLE-ERROR").ok_or(ConditionError::NotACondition)?;
    let condition = make_condition(&mut ctx, &runtime, class, &[])?;
    let condition = HeapRootedWord::new(&ctx, condition)?;
    CONDITION.set(Some(HeapRootedWord::new(&ctx, condition.get())?));
    let name = make_string(&mut ctx, &runtime, &"CONTINUE".chars().collect::<Vec<_>>())?;
    let name = HeapRootedWord::new(&ctx, name)?;

    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let result = cerror(&mut ctx, &runtime, Word::NIL, condition.get());
    ctx.set_gc_stress(false);

    assert_eq!(result, Err(ConditionError::Unhandled));
    assert!(EXPECTED.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(find_restart(&ctx, name.get())?, None);
    Ok(())
}
