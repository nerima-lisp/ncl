//! `GETHASH-SET` reports storage exhaustion when the table cannot grow.

use ncl_object::{FunctionObject, ObjectError, Runtime, StorageCondition, ThreadContext, Word};

#[test]
fn growing_a_table_without_storage_is_reported() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_hash_tables::register(&runtime, &mut ctx)?;
    let function = |ctx: &mut ThreadContext, package, name| {
        runtime
            .function(ctx, package, name)
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::UndefinedFunction)
    };
    let make = function(&mut ctx, "COMMON-LISP", "MAKE-HASH-TABLE")?;
    let mut table = runtime.call_builtin(&mut ctx, make, &[])?;
    ncl_object::with_root(&mut ctx, &mut table, |ctx, table| {
        let set = function(ctx, "NCL-EXT", "GETHASH-SET")?;
        ctx.thread_access().set_fail_allocation_after_for_test(0)?;
        let failure = (0..1024).find_map(|key| {
            let key = Word::fixnum(key);
            runtime
                .call_builtin(ctx, set, &[key, table.get(), key])
                .err()
        });
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        assert_eq!(
            failure,
            Some(ObjectError::Storage(StorageCondition::CapacityExceeded))
        );
        Ok(())
    })
}
