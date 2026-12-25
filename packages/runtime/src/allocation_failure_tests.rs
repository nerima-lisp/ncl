//! Allocation failures while loading or compiling source reach the caller.

use crate::{Runtime, RuntimeError, RuntimeOptions};
use ncl_object::ObjectError;

/// Bounds both searches; loading or compiling these sources allocates far less.
const ALLOCATION_LIMIT: usize = 1 << 16;

fn fail_allocation_after(runtime: &mut Runtime, count: usize) -> Result<(), RuntimeError> {
    runtime
        .context
        .thread_access()
        .set_fail_allocation_after_for_test(count)
        .map_err(ObjectError::from)?;
    Ok(())
}

fn standard_functions_install_after(count: usize) -> Result<bool, RuntimeError> {
    let mut runtime = Runtime::new()?;
    fail_allocation_after(&mut runtime, count)?;
    Ok(runtime
        .install_standard_functions(RuntimeOptions::default())
        .is_ok())
}

#[test]
fn the_last_standard_source_reports_a_failed_allocation() -> Result<(), RuntimeError> {
    let mut low = 0;
    let mut high = ALLOCATION_LIMIT;
    assert!(standard_functions_install_after(high)?);
    while low < high {
        let middle = low + (high - low) / 2;
        if standard_functions_install_after(middle)? {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    assert!(low > 0);
    assert!(!standard_functions_install_after(low - 1)?);
    Ok(())
}

#[test]
fn compile_file_reports_failed_allocations_and_recovers() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    let path = std::env::temp_dir().join(format!("ncl-exhaustion-{}.lisp", std::process::id()));
    std::fs::write(&path, "(defun w1-exhaustion () 7)\n")?;
    let mut failures = 0;
    let mut succeeded = false;
    for count in 0..ALLOCATION_LIMIT {
        fail_allocation_after(&mut runtime, count)?;
        let result = runtime.compile_file(&path);
        fail_allocation_after(&mut runtime, usize::MAX)?;
        if result.is_ok() {
            succeeded = true;
            break;
        }
        failures += 1;
    }
    std::fs::remove_file(&path)?;
    assert!(succeeded);
    assert!(failures > 0);
    let fasl = path.with_extension("fasl");
    runtime.load_file(&fasl)?;
    std::fs::remove_file(&fasl)?;
    assert_eq!(
        runtime.eval("(w1-exhaustion)")?,
        ncl_object::Word::fixnum(7)
    );
    Ok(())
}

#[test]
fn a_heap_too_small_for_the_first_objects_is_an_error() -> Result<(), Box<dyn std::error::Error>> {
    let options = RuntimeOptions {
        dynamic_space_size: "64KiB".parse()?,
        ..RuntimeOptions::default()
    };
    assert!(matches!(
        Runtime::with_options(options),
        Err(RuntimeError::Object(ObjectError::Storage(
            ncl_sys::StorageCondition::CapacityExceeded
        )))
    ));
    Ok(())
}
