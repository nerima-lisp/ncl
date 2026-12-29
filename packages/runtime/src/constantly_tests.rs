use crate::{OptimizationMode, Runtime, RuntimeError, RuntimeOptions};
use ncl_object::{HeapRootedWord, ObjectError, StorageCondition};

#[test]
fn constantly_registry_matches_function_cell() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    assert!(runtime.context.values().is_empty());
    assert_eq!(runtime.context.thread_access().multiple_value_count(), 0);
    let function = runtime.eval("(symbol-function 'common-lisp:constantly)")?;
    let function = HeapRootedWord::new(&runtime.context, function)?;
    assert_eq!(
        runtime
            .object
            .function(&mut runtime.context, "COMMON-LISP", "CONSTANTLY"),
        Some(function.get())
    );
    Ok(())
}

#[test]
fn startup_restores_requested_options() -> Result<(), Box<dyn std::error::Error>> {
    let options = RuntimeOptions::new(OptimizationMode::Off, true);
    let runtime = Runtime::with_options(options)?;
    assert_eq!(runtime.access.compilation.options(), options);
    Ok(())
}

#[test]
fn standard_function_evaluation_propagates_allocation_failure() -> Result<(), RuntimeError> {
    let mut runtime = Runtime::new()?;
    runtime
        .context
        .thread_access()
        .set_fail_allocation_after_for_test(0)
        .map_err(ObjectError::from)?;
    assert!(
        runtime
            .install_standard_functions(RuntimeOptions::default())
            .is_err()
    );
    Ok(())
}

fn standard_evaluation_succeeds_after(count: usize) -> Result<bool, RuntimeError> {
    let mut runtime = Runtime::new()?;
    runtime
        .context
        .thread_access()
        .set_fail_allocation_after_for_test(count)
        .map_err(ObjectError::from)?;
    Ok(runtime
        .eval(include_str!("../../lib/macros/lisp/functions.lisp"))
        .is_ok())
}

#[test]
fn standard_function_registry_propagates_allocation_failure() -> Result<(), RuntimeError> {
    let mut high = 1;
    while high < 8192 && !standard_evaluation_succeeds_after(high)? {
        high *= 2;
    }
    assert!(standard_evaluation_succeeds_after(high)?);
    let mut low = 0;
    while low < high {
        let middle = low + (high - low) / 2;
        if standard_evaluation_succeeds_after(middle)? {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    let mut runtime = Runtime::new()?;
    runtime
        .context
        .thread_access()
        .set_fail_allocation_after_for_test(low)
        .map_err(ObjectError::from)?;
    assert!(matches!(
        runtime.install_standard_functions(RuntimeOptions::default()),
        Err(RuntimeError::Object(ObjectError::Storage(
            StorageCondition::CapacityExceeded
        )))
    ));
    Ok(())
}
