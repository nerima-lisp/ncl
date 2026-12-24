//! `&whole` with a destructuring pattern in place of the variable. CLHS 3.4.4
//! allows a pattern anywhere in a macro lambda list where a parameter name can
//! appear, and CLHS 3.4.5 gives DESTRUCTURING-BIND the same syntax.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_forms(cases: &[(&str, &str)]) -> TestResult {
    for (form, expected) in cases {
        let mut runtime = Runtime::new()?;
        runtime.set_gc_stress(true);
        runtime.set_strict_forwarding(true);
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

#[test]
fn whole_destructures_a_nested_pattern() -> TestResult {
    assert_forms(&[
        (
            "(destructuring-bind (&whole (a . b) c . d) '(1 . 2) (list a b c d))",
            "(1 2 1 2)",
        ),
        (
            "(destructuring-bind (&whole (a &rest b) c d) '(1 2) (list a b c d))",
            "(1 (2) 1 2)",
        ),
        (
            "(destructuring-bind ((&whole (a b) c d) e) '((1 2) 3) (list a b c d e))",
            "(1 2 1 2 3)",
        ),
        (
            "(destructuring-bind (&whole w a b) '(1 2) (list w a b))",
            "((1 2) 1 2)",
        ),
    ])
}

#[test]
fn a_dotted_tail_after_optional_parameters_binds_the_rest() -> TestResult {
    assert_forms(&[
        (
            "(destructuring-bind (a &optional b . c) '(1 2 3 4) (list a b c))",
            "(1 2 (3 4))",
        ),
        (
            "(destructuring-bind (a &optional (b) . c) '(1) (list a b c))",
            "(1 NIL NIL)",
        ),
        (
            "(destructuring-bind (&whole (a &optional b . c) &rest d) '(1 2 3) (list a b c d))",
            "(1 2 (3) (1 2 3))",
        ),
    ])
}

#[test]
fn whole_pattern_rejects_a_list_of_another_shape() -> TestResult {
    assert_forms(&[(
        "(handler-case (destructuring-bind (&whole (a) b c) '(1 2) (list a b c)) \
           (error () :rejected))",
        ":REJECTED",
    )])
}
