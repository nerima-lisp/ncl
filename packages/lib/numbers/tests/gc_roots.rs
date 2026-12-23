//! Regression for RANDOM leaving its state rooted on an error return.

use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, pop_root, push_root};

#[test]
fn rejected_random_limit_leaves_the_root_stack_balanced() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_numbers::register(&runtime)?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "RANDOM")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function).map_err(|_| ObjectError::TypeError)?;

    let mut sentinel = Word::NIL;
    let sentinel_root = push_root(&mut ctx, &mut sentinel);
    let result = runtime.call_builtin(&mut ctx, function, &[Word::NIL]);
    assert!(pop_root(&mut ctx, sentinel_root));
    assert_eq!(result, Err(ObjectError::TypeError));
    Ok(())
}
