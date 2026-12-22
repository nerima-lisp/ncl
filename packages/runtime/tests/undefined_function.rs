//! An undefined function call signals `UNDEFINED-FUNCTION` (CLHS 3.2.2.3, 5.1.2).

use ncl_runtime::Runtime;

fn eval(source: &str) -> Result<String, String> {
    let mut runtime = Runtime::new().map_err(|error| error.to_string())?;
    let value = runtime.eval(source).map_err(|error| error.to_string())?;
    Ok(runtime.format_result(value))
}

#[test]
fn a_call_is_caught_by_its_condition_type() {
    for source in [
        "(handler-case (w1-absent) (undefined-function (c) (cell-error-name c)))",
        "(funcall (compile nil '(lambda () (handler-case (w1-absent) (undefined-function (c) (cell-error-name c))))))",
        "(handler-case (funcall 'w1-absent) (undefined-function (c) (cell-error-name c)))",
        "(handler-case (apply 'w1-absent nil) (undefined-function (c) (cell-error-name c)))",
        "(handler-case (eval '(w1-absent 1 2 3 4 5)) (undefined-function (c) (cell-error-name c)))",
    ] {
        assert_eq!(
            eval(source),
            Ok("COMMON-LISP-USER:W1-ABSENT".to_owned()),
            "{source}"
        );
    }
}
