//! Generic builtin calls preserve rooted arguments and error behavior.

use ncl_runtime::Runtime;

#[test]
fn generic_builtin_arguments_survive_gc() -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    for (form, expected) in [
        ("(list)", "NIL"),
        ("(list (list 1))", "((1))"),
        (
            "(list (list 1) (list 2) (list 3) (list 4))",
            "((1) (2) (3) (4))",
        ),
        (
            "(list (list 1) (list 2) (list 3) (list 4) (list 5))",
            "((1) (2) (3) (4) (5))",
        ),
        (
            "(handler-case (cddr '(1 . 2)) (type-error (e) (type-error-datum e)))",
            "2",
        ),
    ] {
        let result = runtime.eval(form)?;
        assert_eq!(runtime.format_result(result), expected);
    }
    Ok(())
}
