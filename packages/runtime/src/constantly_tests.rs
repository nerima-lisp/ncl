use crate::{OptimizationMode, Runtime, RuntimeOptions};
use ncl_object::HeapRootedWord;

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
    assert_eq!(runtime.options, options);
    Ok(())
}
