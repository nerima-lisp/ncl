//! Storage failures are signaled to active handlers.

use ncl_runtime::Runtime;

#[test]
fn allocation_capacity_failure_reaches_storage_handler() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime
        .eval("(let ((chunks (make-array 9))) (handler-case (dotimes (i 9) (setf (aref chunks i) (make-array 1000000))) (storage-condition () :caught)))")
        ?;
    assert_eq!(runtime.format_result(result), ":CAUGHT");
    Ok(())
}

#[test]
fn compiled_type_error_after_allocation_failure() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let exhaustion = runtime.eval("(let ((chunks (make-array 9))) (dotimes (i 9) (setf (aref chunks i) (make-array 1000000))))");
    assert!(matches!(
        exhaustion,
        Err(ncl_runtime::RuntimeError::PendingCondition { .. })
    ));
    let result = runtime.eval("(funcall (compile nil '(lambda () (handler-case (car 1) (type-error (c) (type-error-datum c))))))")?;
    assert_eq!(runtime.format_result(result), "1");
    Ok(())
}

#[test]
fn unhandled_compiled_type_error_after_allocation_failure_retains_condition()
-> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let exhaustion = runtime.eval("(let ((chunks (make-array 9))) (dotimes (i 9) (setf (aref chunks i) (make-array 1000000))))");
    assert!(matches!(
        exhaustion,
        Err(ncl_runtime::RuntimeError::PendingCondition { .. })
    ));
    let result = runtime.eval("(funcall (compile nil '(lambda () (car 9))))");
    assert!(
        matches!(result, Err(ncl_runtime::RuntimeError::PendingCondition { .. })),
        "{result:?}"
    );
    Ok(())
}
