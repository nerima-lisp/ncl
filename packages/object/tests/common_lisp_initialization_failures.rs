//! Error propagation during Common Lisp symbol initialization.

use ncl_object::package::FindStatus;
use ncl_object::{
    HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, allocate,
    intern_standard_common_lisp_symbols, with_rooted_slice,
};
use ncl_sys::{HeapConfig, StorageCondition, Word};

#[test]
fn unregistered_thread_cannot_initialize_standard_symbols() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    assert_eq!(
        intern_standard_common_lisp_symbols(&mut ctx, &runtime),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn initialization_can_be_retried_after_heap_exhaustion() -> Result<(), ObjectError> {
    let config = HeapConfig {
        dynamic_space_size: 16 * 1024 * 1024,
        bytes_considered_between_gcs: 4 * 1024 * 1024,
    };
    let root_count = config.dynamic_space_size / (64 * std::mem::size_of::<Word>()) + 128;
    let runtime = Runtime::with_config(config)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
    let package = HeapRootedWord::new(&ctx, package)?;
    for name in include_str!("../src/common_lisp_symbols.txt")
        .lines()
        .take(8)
    {
        let (_, status) = Package::from_word(package.get()).intern(&mut ctx, &runtime, name)?;
        assert_eq!(status, FindStatus::External);
    }
    let first = Package::from_word(package.get())
        .find_symbol_by_name(&mut ctx, "&ALLOW-OTHER-KEYS")?
        .unwrap_or_else(|| panic!("first standard symbol missing"));
    let first = HeapRootedWord::new(&ctx, first.0)?;

    with_rooted_slice(&mut ctx, &vec![Word::NIL; root_count], |ctx, roots| {
        let mut allocated = 0;
        for words in [64, 16, 4, 1] {
            while allocated < roots.len() {
                match allocate(ctx, &runtime, 0x7f, words) {
                    Ok(value) => {
                        roots[allocated] = value;
                        allocated += 1;
                    }
                    Err(ObjectError::Storage(StorageCondition::CapacityExceeded)) => break,
                    Err(error) => return Err(error),
                }
            }
        }
        assert!(allocated < roots.len());
        assert_eq!(
            intern_standard_common_lisp_symbols(ctx, &runtime),
            Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
        );
        Ok(())
    })?;

    ctx.collect(true)?;
    intern_standard_common_lisp_symbols(&mut ctx, &runtime)?;
    assert_eq!(
        runtime.ensure_package(&mut ctx, "COMMON-LISP")?,
        package.get()
    );
    let package = Package::from_word(package.get());
    assert_eq!(
        package.find_symbol_by_name(&mut ctx, "&ALLOW-OTHER-KEYS")?,
        Some((first.get(), FindStatus::External))
    );
    for name in include_str!("../src/common_lisp_symbols.txt").lines() {
        assert!(matches!(
            package.find_symbol_by_name(&mut ctx, name)?,
            Some((_, FindStatus::External))
        ));
    }
    Ok(())
}
