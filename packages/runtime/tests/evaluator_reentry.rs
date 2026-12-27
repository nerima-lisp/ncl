//! Re-entry across nested evaluation and native callbacks.

use std::path::PathBuf;

use ncl_runtime::Runtime;

struct Source(PathBuf);

impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("fasl"));
    }
}

#[test]
fn nested_clean_compile_keeps_the_outer_deferred_failure() -> Result<(), Box<dyn std::error::Error>>
{
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("evaluator-reentry-{}.lisp", std::process::id()));
    let source = Source(path);
    let mut runtime = Runtime::new()?;
    std::fs::write(
        &source.0,
        "(defun deferred-loop () (loop for x from 1 for x from 2))\n\
         (eval-when (:compile-toplevel) (compile nil '(lambda () 42)))",
    )?;
    let (_, failure) = runtime.compile_file(&source.0)?;
    assert!(failure);
    std::fs::write(
        &source.0,
        "(eval-when (:compile-toplevel) (compile nil '(lambda () 42)))",
    )?;
    let (_, failure) = runtime.compile_file(&source.0)?;
    assert!(!failure);
    Ok(())
}

#[test]
fn find_if_predicate_handles_a_condition() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(
        "(eql (find-if (lambda (x) (handler-case (if (= x 2) (error \"stop\") nil)\
                     (error () t))) '(1 2 3)) 2)",
    )?;
    assert_eq!(runtime.format_result(value), "T");
    Ok(())
}

#[test]
fn nested_macrolet_compiles_its_expander_during_expansion() -> Result<(), Box<dyn std::error::Error>>
{
    let mut runtime = Runtime::new()?;
    let value =
        runtime.eval("(macrolet ((outer () '(macrolet ((inner () 42)) (inner)))) (outer))")?;
    assert_eq!(runtime.format_result(value), "42");
    Ok(())
}
