//! Capture optimized IR for the cl-bench DIV2 functions.

use ncl_runtime::{Runtime, RuntimeOptions};
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn inspect_div2_loop() -> Result<(), Box<dyn std::error::Error>> {
    let captured = Rc::new(RefCell::new(Vec::new()));
    let output = Rc::clone(&captured);
    let mut runtime = Runtime::with_options_and_pass_runner(
        RuntimeOptions::default(),
        move |passes, module| {
            let report = passes.run(module)?;
            output
                .borrow_mut()
                .extend(module.functions.iter().map(ToString::to_string));
            Ok(report)
        },
    )?;
    runtime.eval(
        "(defun iterative-div2 (l) (do ((l l (cddr l)) (a () (push (car l) a))) ((null l) a)))",
    )?;
    runtime.eval(
        "(defun div2-test-1 (l) (do ((i 300 (1- i))) ((zerop i)) \
         (iterative-div2 l) (iterative-div2 l) (iterative-div2 l) (iterative-div2 l)))",
    )?;
    let ir = captured.borrow().join("\n");
    assert!(ir.is_empty(), "{ir}");
    Ok(())
}
