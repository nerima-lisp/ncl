#![expect(clippy::unwrap_used, reason = "tests assert on builtin failures")]

use ncl_object::{RustBuiltin, make_cons, make_string};
use ncl_sys::StorageCondition;

use super::*;

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    function: RustBuiltin,
    args: &[Word],
) -> Result<Word, ObjectError> {
    function(
        ctx,
        runtime,
        &BuiltinArgs::new(args),
        &mut MultipleValues::new(),
    )
}

#[test]
fn every_builtin_rejects_a_missing_argument() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();

    let cases: [(RustBuiltin, &[Word]); 6] = [
        (mutex_make, &[]),
        (mutex_make, &[Word::NIL]),
        (mutex_lock, &[]),
        (mutex_lock, &[Word::NIL]),
        (mutex_try_lock, &[]),
        (mutex_unlock, &[]),
    ];
    for (function, args) in cases {
        assert_eq!(
            call(&mut ctx, &runtime, function, args),
            Err(ObjectError::TypeError)
        );
    }
}

#[test]
fn mutex_lock_rejects_a_timeout_that_is_not_a_duration() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let pair = make_cons(&mut ctx, &runtime, Word::fixnum(0), Word::NIL).unwrap();

    for timeout in [Word::TRUE, pair] {
        assert_eq!(
            call(&mut ctx, &runtime, mutex_lock, &[Word::NIL, timeout]),
            Err(ObjectError::TypeError)
        );
    }
}

#[test]
fn thread_errors_keep_their_meaning_as_object_errors() {
    let storage = ObjectError::Storage(StorageCondition::ThreadNotRegistered);

    assert_eq!(object_error(ThreadError::Object(storage)), storage);
    assert_eq!(object_error(ThreadError::NotAMutex), ObjectError::TypeError);
    assert_eq!(object_error(ThreadError::MissingClass), ObjectError::Layout);
    assert_eq!(
        object_error(ThreadError::RootStackCorrupted),
        ObjectError::RootStackCorrupted
    );
    assert_eq!(
        object_error(ThreadError::Deadlock),
        ObjectError::ControlError
    );
}

#[test]
fn installation_reports_an_unregistered_context() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();

    assert!(install(&runtime, &mut ctx).is_err());
}

#[test]
fn the_builtins_make_take_and_release_a_mutex() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    crate::register(&runtime, &mut ctx).unwrap();
    let name = make_string(&mut ctx, &runtime, &['m']).unwrap();
    let plain = call(&mut ctx, &runtime, mutex_make, &[name, Word::NIL]).unwrap();
    let cases: [(RustBuiltin, &[Word], Result<Word, ObjectError>); 7] = [
        (mutex_try_lock, &[plain], Ok(Word::TRUE)),
        (mutex_try_lock, &[plain], Ok(Word::NIL)),
        (mutex_lock, &[plain, Word::fixnum(0)], Ok(Word::NIL)),
        (mutex_unlock, &[plain], Ok(Word::NIL)),
        (mutex_lock, &[plain, Word::NIL], Ok(Word::TRUE)),
        (mutex_unlock, &[plain], Ok(Word::NIL)),
        (mutex_unlock, &[plain], Err(ObjectError::ControlError)),
    ];
    for (step, (function, args, expected)) in cases.into_iter().enumerate() {
        assert_eq!(
            call(&mut ctx, &runtime, function, args),
            expected,
            "step {step}"
        );
    }

    let recursive = call(&mut ctx, &runtime, mutex_make, &[Word::NIL, Word::TRUE]).unwrap();
    for _ in 0..2 {
        assert_eq!(
            call(&mut ctx, &runtime, mutex_try_lock, &[recursive]),
            Ok(Word::TRUE)
        );
    }

    let pair = make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL).unwrap();
    let rejected: [(RustBuiltin, &[Word]); 4] = [
        (mutex_make, &[Word::fixnum(1), Word::NIL]),
        (mutex_lock, &[pair, Word::NIL]),
        (mutex_try_lock, &[pair]),
        (mutex_unlock, &[pair]),
    ];
    for (function, args) in rejected {
        assert_eq!(
            call(&mut ctx, &runtime, function, args),
            Err(ObjectError::TypeError)
        );
    }
}
