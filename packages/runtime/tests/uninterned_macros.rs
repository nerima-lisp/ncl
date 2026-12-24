//! Global macros named by uninterned symbols.
use ncl_runtime::Runtime;

fn assert_forms(cases: &[(&str, &str)]) -> Result<(), Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    for &(source, expected) in cases {
        let value = runtime
            .eval(source)
            .map_err(|error| format!("{source}: {error:?}"))?;
        assert_eq!(runtime.format_result(value), expected, "{source}");
    }
    Ok(())
}

#[test]
fn an_uninterned_symbol_names_a_global_macro() -> Result<(), Box<dyn std::error::Error>> {
    assert_forms(&[
        (
            "(let ((name (gensym))) \
               (setf (macro-function name) (macro-function 'pop)) \
               (eval `(let ((x '(a b c))) (list (,name x) x))))",
            "(A (B C))",
        ),
        (
            "(let ((name (gensym))) \
               (eval `(defmacro ,name (x) (list 'quote x))) \
               (list (eval `(,name (a b))) \
                     (funcall (compile nil `(lambda () (,name (c)))))))",
            "((A B) (C))",
        ),
        (
            "(let ((first (make-symbol \"M\")) (second (make-symbol \"M\"))) \
               (eval `(defmacro ,first () 1)) \
               (eval `(defmacro ,second () 2)) \
               (eval `(list (,first) (,second))))",
            "(1 2)",
        ),
    ])
}
