//! Allocation failures during generic function redefinition are reported.

use ncl_object::{
    BuiltinArgs, FunctionObject, Local, MultipleValues, ObjectError, Runtime, Scope,
    StorageCondition, ThreadContext, Word,
};

const LIMIT: usize = 1024;
const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);

#[test]
fn redefinition_can_be_retried_after_each_allocation_failure() -> Result<(), ObjectError> {
    for count in 0..LIMIT {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        ncl_clos::register(&runtime, &mut ctx)?;
        let mut scope = Scope::new(&mut ctx);
        let name = scope.intern(&runtime, "COMMON-LISP", "ALLOCATE-INSTANCE")?;
        let parameter = scope.intern(&runtime, "NCL", "REDEFINITION-TEST-CLASS")?;
        let parameters = scope.root_many(&[Local::from_word(scope.get(parameter).as_word())]);
        let lambda_list = scope.make_list(&runtime, &parameters)?;
        let builtin = runtime
            .function(scope.context_mut(), "COMMON-LISP", "%CLOS-REDEFINE-GENERIC")
            .ok_or(ObjectError::Layout)?;
        let builtin = FunctionObject::try_from(builtin)?;
        let implementation = runtime
            .builtin_implementation(scope.context(), builtin)
            .ok_or(ObjectError::Layout)?;
        let arguments = [name, lambda_list].map(|value| scope.get(value).as_word());
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(count)?;
        let result = (implementation.function)(
            scope.context_mut(),
            &runtime,
            &BuiltinArgs::new(&arguments),
            &mut MultipleValues::new(),
        );
        scope
            .context_mut()
            .thread_access()
            .set_fail_allocation_after_for_test(usize::MAX)?;
        match result {
            Ok(_) => {
                assert!(count > 0);
                return Ok(());
            }
            Err(error) => {
                assert_eq!(error, EXHAUSTED, "allocation {count}");
                let arguments = [name, lambda_list].map(|value| scope.get(value).as_word());
                assert!(
                    (implementation.function)(
                        scope.context_mut(),
                        &runtime,
                        &BuiltinArgs::new(&arguments),
                        &mut MultipleValues::new()
                    )
                    .is_ok(),
                    "retry after allocation {count}"
                );
            }
        }
    }
    panic!("redefinition did not succeed within {LIMIT} allocations");
}
