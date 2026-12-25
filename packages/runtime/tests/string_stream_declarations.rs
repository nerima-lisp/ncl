//! A declaration at the start of the body of `WITH-INPUT-FROM-STRING` or
//! `WITH-OUTPUT-TO-STRING` applies to the stream variable.
use ncl_runtime::Runtime;

fn assert_results(cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for (source, expected) in cases {
        let value = runtime
            .eval(source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{source}");
    }
}

#[test]
fn a_special_declaration_applies_to_the_input_stream() {
    assert_results(&[
        (
            "(with-input-from-string (*in* \"abc\")
               (declare (special *in*))
               (read-line (make-synonym-stream '*in*)))",
            "\"abc\"",
        ),
        (
            "(let (index)
               (list (with-input-from-string (*in* \"abcdef\" :start 1 :index index)
                       (declare (special *in*))
                       (declare (optimize speed))
                       (read-char (make-synonym-stream '*in*)))
                     index))",
            "(#\\b 2)",
        ),
    ]);
}

#[test]
fn a_special_declaration_applies_to_the_output_stream() {
    assert_results(&[
        (
            "(with-output-to-string (*out*)
               (declare (special *out*))
               (write-string \"abc\" (make-synonym-stream '*out*)))",
            "\"abc\"",
        ),
        (
            "(let ((text (make-array 0 :element-type 'character :adjustable t :fill-pointer t)))
               (list (with-output-to-string (*out* text)
                       (declare (special *out*))
                       (write-string \"abc\" (make-synonym-stream '*out*))
                       1)
                     (coerce text 'simple-string)))",
            "(1 \"abc\")",
        ),
    ]);
}

#[test]
fn a_body_may_have_only_declarations_or_no_forms() {
    assert_results(&[
        (
            "(with-input-from-string (s \"abc\") (declare (ignorable s)))",
            "NIL",
        ),
        ("(with-output-to-string (s))", "\"\""),
        (
            "(with-output-to-string (s) (declare (ignorable s)))",
            "\"\"",
        ),
    ]);
}
