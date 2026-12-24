use ncl_object::StorageCondition;

use super::*;

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds the sweep: two allocations for each argument of the test process.
const ALLOCATION_LIMIT: usize = 1024;

#[test]
fn binding_the_command_line_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let package = runtime.ensure_package(&mut ctx, "NCL-IMAGE")?;
        let (symbol, _status) =
            Package::from_word(package).intern(&mut ctx, &runtime, "*POSIX-ARGV*")?;
        ctx.thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = bind_command_line(&runtime, &mut ctx, symbol);
        ctx.thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        match result {
            Ok(()) => {
                assert!(count > 0, "binding the command line allocates nothing");
                return Ok(());
            }
            Err(error) => assert_eq!(error, EXHAUSTED, "at allocation {count}"),
        }
    }
    Err(EXHAUSTED)
}
