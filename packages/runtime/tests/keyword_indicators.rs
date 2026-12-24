//! Indicators that are not symbols in keyword position (CLHS 3.5.1.5).

use ncl_runtime::Runtime;

#[test]
fn an_indicator_that_is_not_a_symbol_is_a_program_error() -> Result<(), Box<dyn std::error::Error>>
{
    for call in [
        "(funcall (lambda (&key a) a) 1 2)",
        "(funcall (lambda (&key a &allow-other-keys) a) 1 2)",
        "(funcall (lambda (&key a) a) :allow-other-keys t \"a\" 2)",
        "(progn (eval '(defun keyed (x &key a) (list x a))) (eval '(keyed 0 :a 1 2 3)))",
    ] {
        let form = format!("(handler-case {call} (program-error () :program-error))");
        let mut runtime = Runtime::new()?;
        let value = runtime
            .eval(&form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), ":PROGRAM-ERROR", "{form}");
    }
    Ok(())
}
