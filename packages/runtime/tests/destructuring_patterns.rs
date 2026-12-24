//! Optional parameters and malformed patterns of DESTRUCTURING-BIND
//! (CLHS 3.4.4 and 3.4.5).

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn evaluate(form: &str) -> Result<String, Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime
        .eval(form)
        .map_err(|error| format!("{form}: {error}"))?;
    Ok(runtime.format_result(value))
}

/// Whether the pattern itself is refused, before any value is matched.
fn expansion_outcome(pattern: &str) -> Result<String, Box<dyn std::error::Error>> {
    evaluate(&format!(
        "(handler-case (progn (macroexpand-1 '(destructuring-bind {pattern} nil nil)) :expanded) \
           (error () :error))"
    ))
}

#[test]
fn optional_parameters_report_whether_an_argument_was_supplied() -> TestResult {
    const CASES: &[(&str, &str)] = &[
        (
            "(destructuring-bind (a &optional (b 8 b-p) (c 9 c-p)) '(1 2) (list a b b-p c c-p))",
            "(1 2 T 9 NIL)",
        ),
        (
            "(destructuring-bind (&optional (a 8 a-p)) '(nil) (list a a-p))",
            "(NIL T)",
        ),
        (
            "(destructuring-bind (&optional ((a b) '(8 9) pair-p)) '() (list a b pair-p))",
            "(8 9 NIL)",
        ),
    ];
    for (form, expected) in CASES {
        assert_eq!(evaluate(form)?, *expected, "{form}");
    }
    Ok(())
}

#[test]
fn a_pattern_outside_the_lambda_list_syntax_is_an_error() -> TestResult {
    const PATTERNS: &[&str] = &[
        "(&whole)",
        "(&whole (a &rest))",
        "((a &rest))",
        "(&rest (a &rest))",
        "(&rest a b)",
        "(&optional a &rest)",
        "(&optional a &rest (b &rest))",
        "(&optional (a 1 . 2))",
        "(&optional ((a &rest)))",
        "(&aux (a . 1))",
    ];
    for pattern in PATTERNS {
        assert_eq!(expansion_outcome(pattern)?, ":ERROR", "{pattern}");
    }
    assert_eq!(expansion_outcome("(&whole a b &optional c)")?, ":EXPANDED");
    Ok(())
}
