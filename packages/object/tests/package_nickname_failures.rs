//! Standard package nicknames report failures during registration.

use ncl_object::package::NICKNAMES;
use ncl_object::{HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_string, put};
use ncl_sys::StorageCondition;

#[test]
fn standard_nickname_registration_recovers_from_allocation_failure() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let package = HeapRootedWord::new(&ctx, package)?;
    let nickname = make_string(&mut ctx, &runtime, &['C', 'L'])?;
    assert!(runtime.unregister_package_name(&mut ctx, nickname)?);
    put(&mut ctx, package.get(), NICKNAMES, Word::NIL)?;

    ctx.thread_access().set_fail_allocation_after_for_test(1)?;
    let result = runtime.ensure_package(&mut ctx, "COMMON-LISP");
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(
        result,
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    assert_eq!(runtime.find_package(&ctx, "CL"), None);
    assert_eq!(
        runtime.ensure_package(&mut ctx, "COMMON-LISP")?,
        package.get()
    );
    assert_eq!(runtime.find_package(&ctx, "CL"), Some(package.get()));
    Ok(())
}

#[test]
fn standard_nickname_registration_rejects_a_malformed_list() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let package = HeapRootedWord::new(&ctx, package)?;
    let nickname = make_string(&mut ctx, &runtime, &['C', 'L'])?;
    assert!(runtime.unregister_package_name(&mut ctx, nickname)?);
    put(&mut ctx, package.get(), NICKNAMES, Word::fixnum(1))?;

    assert_eq!(
        runtime.ensure_package(&mut ctx, "COMMON-LISP"),
        Err(ObjectError::Layout)
    );
    assert_eq!(runtime.find_package(&ctx, "CL"), None);
    Ok(())
}
