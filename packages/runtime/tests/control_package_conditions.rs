//! Control and package failures reach handlers with their specific types.
use ncl_runtime::Runtime;

#[test]
fn compiled_throw_reaches_outer_serious_condition_handler() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    let result = runtime.eval("(handler-case (funcall (compile nil '(lambda () (throw 'nosuch 1)))) (serious-condition () :caught))")?;
    assert_eq!(runtime.format_result(result), ":CAUGHT");
    Ok(())
}

#[test]
fn control_and_package_errors_have_specific_types() -> Result<(), Box<dyn std::error::Error>> {
    for source in [
        "(handler-case (invoke-restart 'nosuch) (control-error () :caught))",
        "(progn (make-package \"ERRMAP-DUPLICATE\") (handler-case (make-package \"ERRMAP-DUPLICATE\") (package-error () :caught)))",
        "(handler-case (funcall (compile nil '(lambda () (throw 'nosuch 1)))) (control-error () :caught))",
        "(funcall (compile nil '(lambda () (handler-case (throw 'nosuch 1) (control-error () :caught)))))",
    ] {
        let mut runtime = Runtime::new()?;
        let result = runtime.eval(source)?;
        assert_eq!(runtime.format_result(result), ":CAUGHT", "{source}");
    }
    Ok(())
}

#[test]
fn compiled_throw_runs_cleanup_before_outer_handler() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let result = runtime.eval("(progn (defparameter *errmap-cleaned* nil) (handler-case (funcall (compile nil '(lambda () (unwind-protect (throw 'nosuch 1) (setq *errmap-cleaned* t))))) (control-error () nil)) *errmap-cleaned*)")?;
    assert_eq!(runtime.format_result(result), "T");
    Ok(())
}
