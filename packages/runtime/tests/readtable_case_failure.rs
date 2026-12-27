//! READTABLE-CASE registration propagates allocation failures.
use ncl_object::{ObjectError, Runtime, StorageCondition, ThreadContext};

#[test]
fn reader_registration_propagates_late_allocation_failure() -> Result<(), ObjectError> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = ncl_reader::register(&runtime, &mut ctx);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        let copy = runtime
            .function(&mut ctx, "COMMON-LISP", "COPY-READTABLE")
            .is_some();
        let reader = runtime
            .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
            .is_some();
        if copy && !reader {
            assert_eq!(
                result,
                Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
            );
            return Ok(());
        }
    }
    panic!("no allocation failure reached READ-FROM-STRING registration");
}

#[test]
fn readtable_case_registration_propagates_allocation_failure() -> Result<(), ObjectError> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = ncl_reader::register(&runtime, &mut ctx);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        let reader = runtime
            .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
            .is_some();
        let getter = runtime
            .function(&mut ctx, "COMMON-LISP", "READTABLE-CASE")
            .is_some();
        if reader && !getter {
            assert_eq!(
                result,
                Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
            );
            return Ok(());
        }
    }
    panic!("no allocation failure reached READTABLE-CASE registration");
}

#[test]
fn getter_propagates_keyword_allocation_failure() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_reader::register(&runtime, &mut ctx)?;
    let table =
        ncl_reader::standard_readtable(&mut ctx, &runtime).unwrap_or_else(|e| panic!("{e:?}"));
    let table = ncl_object::HeapRootedWord::new(&ctx, table.object().as_word())?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "READTABLE-CASE")
        .ok_or(ObjectError::Layout)?;
    let function = ncl_object::FunctionObject::try_from(function)?;
    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let result = runtime.call_builtin_from_generated_code(&mut ctx, function, &[table.get()]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert_eq!(
        result,
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    Ok(())
}
