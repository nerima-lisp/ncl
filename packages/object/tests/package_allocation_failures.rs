//! Package construction and interning report allocation failures.

use ncl_object::package::{EXTERNAL, FindStatus, INTERNAL, USE_LIST};
use ncl_object::{
    HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, make_cons, make_string, put,
};
use ncl_sys::StorageCondition;

fn assert_failure_still_pending(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    count: usize,
) -> Result<(), ObjectError> {
    for _ in 0..=count {
        if let Err(error) = make_string(ctx, runtime, &['X']) {
            assert_eq!(
                error,
                ObjectError::Storage(StorageCondition::CapacityExceeded)
            );
            return Ok(());
        }
    }
    panic!("allocation failure was consumed before the operation succeeded");
}

#[test]
fn package_construction_reports_each_allocation_failure() -> Result<(), ObjectError> {
    let mut failures = 0;
    for count in 0..64 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ctx.thread_access().set_fail_allocation_after_for_test(count)?;
        let result = Package::new(&mut ctx, &runtime, "NCL-ALLOCATION-TEST");
        match result {
            Ok(_) => {
                assert!(failures > 0);
                assert_failure_still_pending(&mut ctx, &runtime, count)?;
                return Ok(());
            }
            Err(error) => {
                ctx.thread_access()
                    .set_fail_allocation_after_for_test(usize::MAX)?;
                assert_eq!(
                    error,
                    ObjectError::Storage(StorageCondition::CapacityExceeded)
                );
                failures += 1;
                Package::new(&mut ctx, &runtime, "NCL-ALLOCATION-RETRY")?;
            }
        }
    }
    panic!("package construction did not succeed within the allocation bound");
}

#[test]
fn intern_reports_each_allocation_failure_and_can_be_retried() -> Result<(), ObjectError> {
    let mut failures = 0;
    for count in 0..64 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let package = Package::new(&mut ctx, &runtime, "NCL-ALLOCATION-TEST")?;
        let package = HeapRootedWord::new(&ctx, package.as_word())?;
        ctx.thread_access().set_fail_allocation_after_for_test(count)?;
        let result = Package::from_word(package.get()).intern(&mut ctx, &runtime, "NCL-TEST");
        match result {
            Ok(_) => {
                assert!(failures > 0);
                assert_failure_still_pending(&mut ctx, &runtime, count)?;
                return Ok(());
            }
            Err(error) => {
                ctx.thread_access()
                    .set_fail_allocation_after_for_test(usize::MAX)?;
                assert_eq!(
                    error,
                    ObjectError::Storage(StorageCondition::CapacityExceeded)
                );
                failures += 1;
                let (symbol, status) =
                    Package::from_word(package.get()).intern(&mut ctx, &runtime, "NCL-TEST")?;
                assert_eq!(status, FindStatus::Internal);
                let symbol = HeapRootedWord::new(&ctx, symbol)?;
                assert_eq!(
                    Package::from_word(package.get()).find_symbol_by_name(&mut ctx, "NCL-TEST")?,
                    Some((symbol.get(), FindStatus::Internal))
                );
            }
        }
    }
    panic!("intern did not succeed within the allocation bound");
}

#[test]
fn package_lookup_rejects_malformed_tables_and_use_lists() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    assert!(matches!(
        Package::from_word(Word::fixnum(1)).find_symbol_by_name(&mut ctx, "NOT-PRESENT"),
        Err(ObjectError::TypeError | ObjectError::Layout)
    ));

    for slot in [INTERNAL, EXTERNAL, USE_LIST] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let package = Package::new(&mut ctx, &runtime, "NCL-MALFORMED-TEST")?;
        put(&mut ctx, package.as_word(), slot, Word::fixnum(1))?;
        assert!(matches!(
            package.find_symbol_by_name(&mut ctx, "NOT-PRESENT"),
            Err(ObjectError::TypeError | ObjectError::Layout)
        ));
        assert!(matches!(
            package.intern(&mut ctx, &runtime, "NOT-PRESENT"),
            Err(ObjectError::TypeError | ObjectError::Layout)
        ));
    }

    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = Package::new(&mut ctx, &runtime, "NCL-MALFORMED-USED-PACKAGE")?;
    let package = HeapRootedWord::new(&ctx, package.as_word())?;
    let used = make_cons(&mut ctx, &runtime, Word::fixnum(1), Word::NIL)?;
    put(&mut ctx, package.get(), USE_LIST, used)?;
    assert!(matches!(
        Package::from_word(package.get()).find_symbol_by_name(&mut ctx, "NOT-PRESENT"),
        Err(ObjectError::TypeError | ObjectError::Layout)
    ));

    let used_package = Package::new(&mut ctx, &runtime, "NCL-MALFORMED-EXTERNAL")?;
    let used_package = HeapRootedWord::new(&ctx, used_package.as_word())?;
    put(&mut ctx, used_package.get(), EXTERNAL, Word::fixnum(1))?;
    let used = make_cons(&mut ctx, &runtime, used_package.get(), Word::NIL)?;
    put(&mut ctx, package.get(), USE_LIST, used)?;
    assert!(matches!(
        Package::from_word(package.get()).find_symbol_by_name(&mut ctx, "NOT-PRESENT"),
        Err(ObjectError::TypeError | ObjectError::Layout)
    ));
    Ok(())
}
