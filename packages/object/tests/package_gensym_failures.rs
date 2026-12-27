//! Package gensym reports malformed metadata and allocation failures.

use ncl_object::package::GENSYM;
use ncl_object::{
    HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, put, symbol_name,
};
use ncl_sys::StorageCondition;

#[test]
fn gensym_rejects_invalid_package_and_counter() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    assert_eq!(
        Package::from_word(Word::fixnum(1)).gensym(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    let package = Package::new(&mut ctx, &runtime, "GENSYM-INVALID")?;
    put(&mut ctx, package.as_word(), GENSYM, Word::NIL)?;
    assert_eq!(package.gensym(&mut ctx, &runtime), Err(ObjectError::Layout));
    Ok(())
}

#[test]
fn gensym_reports_allocation_failures_and_can_be_retried() -> Result<(), ObjectError> {
    for count in 0..2 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let package = Package::new(&mut ctx, &runtime, "GENSYM-ALLOCATION")?;
        let package = HeapRootedWord::new(&ctx, package.as_word())?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = Package::from_word(package.get()).gensym(&mut ctx, &runtime);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        assert_eq!(
            result,
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
        );
        let symbol = Package::from_word(package.get()).gensym(&mut ctx, &runtime)?;
        assert_ne!(symbol_name(&ctx, symbol)?, Word::NIL);
        let symbol = HeapRootedWord::new(&ctx, symbol)?;
        let next_symbol = Package::from_word(package.get()).gensym(&mut ctx, &runtime)?;
        assert_ne!(symbol.get(), next_symbol);
    }
    Ok(())
}
