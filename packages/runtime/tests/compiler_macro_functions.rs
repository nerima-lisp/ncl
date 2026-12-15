//! Compiler macro definition and access through the runtime.
use ncl_runtime::Runtime;

#[test]
fn compiler_macro_functions_receive_whole_form_and_environment() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in [
        (
            "(progn (define-compiler-macro cmp4-foo (&whole form &environment env x &optional y) (list (eq (car form) 'funcall) x y env)) t)",
            "T",
        ),
        (
            "(funcall (compiler-macro-function 'cmp4-foo) '(funcall (function cmp4-foo) 7 8) 42)",
            "(T 7 8 42)",
        ),
        (
            "(funcall (compiler-macro-function 'cmp4-foo) '(cmp4-foo 7) 42)",
            "(NIL 7 NIL 42)",
        ),
        (
            "(progn (define-compiler-macro (setf cmp4-foo) (new object) (list new object)) t)",
            "T",
        ),
        (
            "(funcall (compiler-macro-function '(setf cmp4-foo)) '((setf cmp4-foo) 1 2) nil)",
            "(1 2)",
        ),
        (
            "(progn (setf (compiler-macro-function 'cmp4-foo) nil) (compiler-macro-function 'cmp4-foo))",
            "NIL",
        ),
        (
            "(functionp (compiler-macro-function '(setf cmp4-foo)))",
            "T",
        ),
    ] {
        let result = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(result), expected, "{source}");
    }
}
