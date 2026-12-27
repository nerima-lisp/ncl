#![expect(
    clippy::unwrap_used,
    reason = "tests assert on condition-system behavior"
)]

//! CLHS `f_cerror`: an unhandled `CERROR` does not return.

use ncl_conditions::{ConditionError, cerror, condition_class, make_condition};
use ncl_object::{FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_string};

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_conditions::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

#[test]
fn unhandled_cerror_leaves_a_pending_exit() {
    let (runtime, mut ctx) = setup();
    let error_class = condition_class(&mut ctx, &runtime, "ERROR").unwrap();
    let condition = make_condition(&mut ctx, &runtime, error_class, &[]).unwrap();

    assert_eq!(
        cerror(&mut ctx, &runtime, Word::NIL, condition),
        Err(ConditionError::Unhandled)
    );
    assert!(ctx.take_non_local_exit());
}

#[test]
fn the_unhandled_cerror_builtin_does_not_return_a_value() {
    let (runtime, mut ctx) = setup();
    let cerror = runtime
        .function(&mut ctx, "COMMON-LISP", "CERROR")
        .and_then(|word| FunctionObject::try_from(word).ok())
        .unwrap();
    let message = make_string(&mut ctx, &runtime, &"bad".chars().collect::<Vec<_>>()).unwrap();

    assert_eq!(
        runtime.call_builtin(&mut ctx, cerror, &[message, message]),
        Err(ObjectError::Unsupported)
    );
    assert!(ctx.take_pending_condition().is_some());
}
