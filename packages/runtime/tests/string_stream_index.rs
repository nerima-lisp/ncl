//! The `:INDEX` argument of `WITH-INPUT-FROM-STRING`.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn check(cases: &[(&str, &str)]) -> TestResult {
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
fn the_index_place_receives_the_position_after_the_body() -> TestResult {
    check(&[
        (
            "(let ((i nil)) (with-input-from-string (s \"abc\" :index i) (read-char s) (read-char s)) i)",
            "2",
        ),
        (
            "(let ((i (list nil))) (with-input-from-string (s \"abc\" :index (car i))) i)",
            "(0)",
        ),
        (
            "(let ((i 7)) (with-input-from-string (s \"abc\" :index i) i))",
            "7",
        ),
    ])
}

#[test]
fn the_index_counts_from_the_start_of_the_string() -> TestResult {
    check(&[
        (
            "(let ((i nil)) (with-input-from-string (s \"abcdef\" :start 2 :index i) (read-char s)) i)",
            "3",
        ),
        (
            "(let ((i nil)) (with-input-from-string (s \"abcdef\" :index i :start 2 :end 4) (read-line s)) i)",
            "4",
        ),
        (
            "(let ((i nil)) (with-input-from-string (s \"abcdef\" :index i :end 4) (read-line s)) i)",
            "4",
        ),
    ])
}

#[test]
fn one_variable_serves_as_both_start_and_index() -> TestResult {
    check(&[
        (
            "(let ((i 1)) (with-input-from-string (s \"abcdef\" :start i :index i) (read-char s)) i)",
            "2",
        ),
        (
            "(let ((i 1)) \
               (with-input-from-string (s \"abcdef\" :start i :index i) (read-char s) (setq i 40)) \
               i)",
            "2",
        ),
    ])
}

#[test]
fn the_arguments_are_evaluated_once_and_in_order() -> TestResult {
    check(&[(
        "(let ((order '()) (i nil)) \
           (with-input-from-string (s (progn (push :string order) \"abcdef\") \
                                      :start (progn (push :start order) 1) \
                                      :index i \
                                      :end (progn (push :end order) 3)) \
             (push (read-char s) order)) \
           (list i (reverse order)))",
        "(2 (:STRING :START :END #\\b))",
    )])
}

#[test]
fn the_body_values_are_returned_with_an_index() -> TestResult {
    check(&[(
        "(let ((i nil)) \
           (list (multiple-value-list (with-input-from-string (s \"abc\" :index i) (values 1 2))) i))",
        "((1 2) 0)",
    )])
}

#[test]
fn a_nonlocal_exit_leaves_the_index_place_alone() -> TestResult {
    check(&[(
        "(let ((i :unset)) \
           (block nil (with-input-from-string (s \"abc\" :index i) (read-char s) (return))) \
           i)",
        ":UNSET",
    )])
}

#[test]
fn a_start_and_an_index_survive_collection() -> TestResult {
    let mut runtime = Runtime::new()?;
    runtime.set_gc_stress(true);
    runtime.set_strict_forwarding(true);
    let value = runtime.eval(
        "(let ((i (list nil))) \
           (list (with-input-from-string (s \"abcdef\" :start 1 :index (car i)) \
                   (read-char s) \
                   (read-char s)) \
                 i))",
    )?;
    assert_eq!(runtime.format_result(value), "(#\\c (3))");
    Ok(())
}
