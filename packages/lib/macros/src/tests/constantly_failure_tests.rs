use ncl_object::{ObjectError, Package, Runtime, StorageCondition, ThreadContext};

#[test]
fn registration_propagates_constant_symbol_allocation_failure() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&runtime)?;
    context
        .thread_access()
        .set_fail_allocation_after_for_test(0)?;
    assert_eq!(
        crate::functions::register(&runtime, &mut context),
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    Ok(())
}

#[test]
fn registration_propagates_missing_package_allocation_failure() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&runtime)?;
    let package = runtime
        .find_package(&context, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let name = Package::from_word(package).name(&context)?;
    assert!(runtime.unregister_package_name(&mut context, name)?);
    context
        .thread_access()
        .set_fail_allocation_after_for_test(0)?;
    assert_eq!(
        crate::functions::register(&runtime, &mut context),
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    Ok(())
}

#[test]
fn registration_propagates_each_allocation_failure() -> Result<(), ObjectError> {
    for allocations in 0..1024 {
        let runtime = Runtime::new()?;
        let mut context = ThreadContext::new();
        context.register(&runtime)?;
        context
            .thread_access()
            .set_fail_allocation_after_for_test(allocations)?;
        match crate::functions::register(&runtime, &mut context) {
            Ok(()) => return Ok(()),
            Err(error) => assert_eq!(
                error,
                ObjectError::Storage(StorageCondition::CapacityExceeded)
            ),
        }
    }
    Err(ObjectError::Layout)
}
