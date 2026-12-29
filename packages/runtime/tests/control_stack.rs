//! The control-stack check on a small thread and under a raised floor.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const CAUGHT: &str = "(handler-case (f 1000000) (storage-condition () :caught))";

fn on_a_small_stack(test: fn() -> TestResult) -> TestResult {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || test().map_err(|error| error.to_string()))?
        .join()
        .map_err(|_| "the test thread panicked")??;
    Ok(())
}

fn assert_caught_twice(definition: &str, expected: &str) -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval(definition)?;
    let result = runtime.eval("(f 1)")?;
    assert_eq!(runtime.format_result(result), expected);
    for _ in 0..2 {
        let result = runtime.eval(CAUGHT)?;
        assert_eq!(runtime.format_result(result), ":CAUGHT");
    }
    Ok(())
}

#[test]
fn a_frame_larger_than_a_page_stops_before_it_is_written() -> TestResult {
    on_a_small_stack(|| {
        let names: Vec<String> = (0..2100).map(|index| format!("v{index}")).collect();
        let bindings: Vec<String> = names.iter().map(|name| format!("({name} n)")).collect();
        assert_caught_twice(
            &format!(
                "(defun f (n) (let ({}) (unless (zerop n) (f (1- n))) (+ {})))",
                bindings.join(" "),
                names.join(" ")
            ),
            "2100",
        )
    })
}

#[test]
fn many_arguments_stop_with_the_condition() -> TestResult {
    on_a_small_stack(|| {
        let arguments = " n".repeat(4000);
        assert_caught_twice(
            &format!(
                "(progn (defun g (&rest r) (if (zerop (car r)) (length r) (f (1- (car r))))) (defun f (n) (g{arguments})))"
            ),
            "4000",
        )
    })
}

#[test]
fn a_raised_floor_stops_recursion_under_gc_stress() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defun f (n) (1+ (f (1+ n))))")?;
    let marker = 0_u8;
    runtime.set_stack_floor(std::ptr::from_ref(&marker).addr() - 1024 * 1024);
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    for _ in 0..2 {
        let result = runtime.eval(CAUGHT)?;
        assert_eq!(runtime.format_result(result), ":CAUGHT");
    }
    Ok(())
}

// Expanding a lambda list this deep takes time that grows with the square of the
// depth reached, so the floor is raised to reach the end of the stack early.
#[test]
fn a_deep_lambda_list_stops_under_a_raised_floor() -> TestResult {
    let mut runtime = Runtime::new()?;
    let marker = 0_u8;
    runtime.set_stack_floor(std::ptr::from_ref(&marker).addr() - 1024 * 1024);
    let result = runtime.eval(
        "(handler-case (let ((x 'v)) (dotimes (i 20000) (setq x (list x))) \
           (eval (list 'destructuring-bind x nil))) \
           (storage-condition () :caught))",
    )?;
    assert_eq!(runtime.format_result(result), ":CAUGHT");
    Ok(())
}

#[test]
fn a_declined_and_unhandled_exhaustion_leaves_the_reserve_usable() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.eval("(defun f (n) (1+ (f n)))")?;
    let declined = runtime.eval("(handler-bind ((storage-condition (lambda (c) nil))) (f 0))");
    assert!(declined.is_err(), "{declined:?}");
    let result = runtime.eval(CAUGHT)?;
    assert_eq!(runtime.format_result(result), ":CAUGHT");
    Ok(())
}
