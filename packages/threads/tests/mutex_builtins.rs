#![expect(clippy::unwrap_used, reason = "tests assert on builtin failures")]

//! The mutex builtins as Lisp calls them.

use ncl_object::{
    FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_cons, make_string,
};

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime.function(ctx, "NCL-THREADS", name).unwrap();
    runtime.call_builtin(ctx, FunctionObject::try_from(function).unwrap(), args)
}

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_threads::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

#[test]
fn a_plain_mutex_refuses_a_second_acquisition_until_it_is_released() {
    let (runtime, mut ctx) = setup();
    let (ctx, runtime) = (&mut ctx, &runtime);
    let name = make_string(ctx, runtime, &['m']).unwrap();
    let mutex = call(ctx, runtime, "MUTEX-MAKE", &[name, Word::NIL]).unwrap();

    let first = call(ctx, runtime, "MUTEX-TRY-LOCK", &[mutex]).unwrap();
    assert_eq!(first, Word::TRUE);
    let second = call(ctx, runtime, "MUTEX-TRY-LOCK", &[mutex]).unwrap();
    assert_eq!(second, Word::NIL);
    let zero = Word::fixnum(0);
    let expired = call(ctx, runtime, "MUTEX-LOCK", &[mutex, zero]).unwrap();
    assert_eq!(expired, Word::NIL);
    call(ctx, runtime, "MUTEX-UNLOCK", &[mutex]).unwrap();
    let again = call(ctx, runtime, "MUTEX-LOCK", &[mutex, Word::NIL]).unwrap();
    assert_eq!(again, Word::TRUE);
}

#[test]
fn a_recursive_mutex_needs_as_many_releases_as_acquisitions() {
    let (runtime, mut ctx) = setup();
    let (ctx, runtime) = (&mut ctx, &runtime);
    let mutex = call(ctx, runtime, "MUTEX-MAKE", &[Word::NIL, Word::TRUE]).unwrap();

    for _ in 0..2 {
        let held = call(ctx, runtime, "MUTEX-TRY-LOCK", &[mutex]).unwrap();
        assert_eq!(held, Word::TRUE);
    }
    for _ in 0..2 {
        call(ctx, runtime, "MUTEX-UNLOCK", &[mutex]).unwrap();
    }
    assert_eq!(
        call(ctx, runtime, "MUTEX-UNLOCK", &[mutex]),
        Err(ObjectError::ControlError)
    );
}

#[test]
fn mutex_builtins_reject_arguments_of_the_wrong_type() {
    let (runtime, mut ctx) = setup();
    let (ctx, runtime) = (&mut ctx, &runtime);
    let not_a_mutex = make_cons(ctx, runtime, Word::NIL, Word::NIL).unwrap();

    for (name, args) in [
        ("MUTEX-MAKE", vec![Word::fixnum(1), Word::NIL]),
        ("MUTEX-TRY-LOCK", vec![not_a_mutex]),
        ("MUTEX-UNLOCK", vec![not_a_mutex]),
    ] {
        assert_eq!(
            call(ctx, runtime, name, &args),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
}
