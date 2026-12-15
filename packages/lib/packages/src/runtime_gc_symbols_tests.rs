use super::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word, gc_args, gc_compat,
};

#[test]
fn compatibility_callback_collects_exactly_once_and_propagates_errors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let input = [Word::fixnum(1), Word::fixnum(2)];
    let args = BuiltinArgs::new(&input);
    assert_eq!(gc_args(&args)?, input);
    let before = ctx.thread_access().heap_epoch();
    let result = gc_compat(&mut ctx, &runtime, &args, &mut MultipleValues::new())?;
    assert_eq!(result, Word::NIL);
    assert_eq!(ctx.thread_access().heap_epoch(), before + 1);
    let mut unregistered = ThreadContext::new();
    assert!(
        gc_compat(
            &mut unregistered,
            &runtime,
            &args,
            &mut MultipleValues::new()
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn compatibility_registration_rejects_an_unregistered_context() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    assert!(super::register_gc_compat(&mut ctx, &runtime).is_err());
    Ok(())
}
