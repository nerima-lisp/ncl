//! Circular list regression tests with a bounded child process.

use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn circular_inputs_terminate() -> Result<(), Box<dyn std::error::Error>> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "circular_inputs_child", "--ignored"])
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(status) = child.try_wait()? {
            assert!(
                status.success(),
                "circular input regression failed: {status}"
            );
            return Ok(());
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            panic!("circular input regression timed out");
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "run only through the bounded parent test"]
fn circular_inputs_child() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = ncl_runtime::Runtime::new()?;
    for source in [
        "(let ((x (list 1))) (setf (cdr x) x) (make-array x))",
        "(let ((x (list (list t)))) (setf (cdr x) x) (copy-pprint-dispatch x))",
        "(let ((x (list 1))) (setf (cdr x) x) (pairlis x x))",
        "(let* ((tail (list #\\a #\\b)) (x (cons #\\c tail))) (setf (cdr (cdr tail)) tail) (string-trim x \"abc\"))",
        "(let ((x (list 1))) (setf (cdr x) x) (find 1 x :end 1))",
        "(let ((x (list 1))) (setf (cdr x) x) (search '(1) x))",
    ] {
        let form = format!("(handler-case {source} (type-error () :caught))");
        let value = runtime.eval(&form)?;
        assert_eq!(runtime.format_result(value), ":CAUGHT", "{source}");
    }
    for (source, expected) in [
        ("(array-dimensions (make-array '(2 3)))", "(2 3)"),
        ("(string-trim '(#\\a #\\b) \"abbaXab\")", "\"X\""),
        ("(find 2 '(1 2 3))", "2"),
    ] {
        let value = runtime.eval(source)?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}
