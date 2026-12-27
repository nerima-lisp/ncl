//! Registration of the array builtins reports every failed allocation.

use ncl_object::{ObjectError, Runtime, StorageCondition, ThreadContext};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds the sweep; registration allocates a few times per builtin.
const ALLOCATION_LIMIT: usize = 8192;

#[test]
fn registration_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_lib_arrays::register_layouts(&runtime)?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = ncl_lib_arrays::register(&runtime, &mut ctx);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        match result {
            Ok(()) => {
                assert!(count > 0);
                return Ok(());
            }
            Err(error) => assert_eq!(error, EXHAUSTED, "allocation {count}"),
        }
    }
    panic!("registration never succeeded");
}
