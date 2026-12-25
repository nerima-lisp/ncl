//! User classes can define methods on the stream functions of `COMMON-LISP`.

use ncl_runtime::Runtime;

fn check(definitions: &[&str], cases: &[(&str, &str)]) {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    for definition in definitions {
        runtime
            .eval(definition)
            .unwrap_or_else(|error| panic!("{definition}: {error}"));
    }
    for (form, expected) in cases {
        let value = runtime
            .eval(form)
            .unwrap_or_else(|error| panic!("{form}: {error}"));
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
}

#[test]
fn stream_functions_call_user_defined_methods() {
    check(
        &[
            "(defclass handle () ((state :initform :open :accessor state)))",
            "(defmethod close ((stream handle) &key abort)
               (setf (state stream) (if abort :aborted :closed)))",
            "(defmethod open-stream-p ((stream handle)) (eq (state stream) :open))",
            "(defmethod stream-element-type ((stream handle)) 'bit)",
            "(defmethod input-stream-p ((stream handle)) :input)",
            "(defmethod output-stream-p ((stream handle)) :output)",
        ],
        &[
            (
                "(let ((s (make-instance 'handle)))
                   (list (open-stream-p s) (close s) (open-stream-p s)))",
                "(T :CLOSED NIL)",
            ),
            ("(close (make-instance 'handle) :abort t)", ":ABORTED"),
            ("(stream-element-type (make-instance 'handle))", "BIT"),
            ("(input-stream-p (make-instance 'handle))", ":INPUT"),
            ("(output-stream-p (make-instance 'handle))", ":OUTPUT"),
        ],
    );
}

#[test]
fn call_next_method_reaches_the_gray_stream_behavior() {
    check(
        &[
            "(defvar *closing* nil)",
            "(defclass sink (ncl-gray:fundamental-character-output-stream) ())",
            "(defmethod close ((stream sink) &key abort)
               (setq *closing* (list abort (open-stream-p stream)))
               (call-next-method))",
        ],
        &[(
            "(let ((s (make-instance 'sink)))
               (close s :abort t)
               (list *closing* (open-stream-p s) (input-stream-p s) (output-stream-p s)))",
            "((T T) NIL NIL T)",
        )],
    );
}

#[test]
fn standard_streams_keep_their_behavior() {
    check(
        &[
            "(defclass handle () ())",
            "(defmethod close ((stream handle) &key abort) abort)",
        ],
        &[
            (
                "(let ((s (make-string-input-stream \"a\")))
                   (list (input-stream-p s) (output-stream-p s) (open-stream-p s)
                         (close s) (open-stream-p s)))",
                "(T NIL T T NIL)",
            ),
            (
                "(let ((s (make-string-output-stream)))
                   (list (input-stream-p s) (output-stream-p s) (close s :abort t)
                         (open-stream-p s)))",
                "(NIL T T NIL)",
            ),
            (
                "(subtypep (stream-element-type (make-string-input-stream \"a\")) 'character)",
                "T",
            ),
        ],
    );
}

#[test]
fn stream_functions_check_their_arguments() {
    let mut cases = Vec::new();
    for name in [
        "close",
        "open-stream-p",
        "stream-element-type",
        "input-stream-p",
        "output-stream-p",
    ] {
        cases.push((
            format!("(handler-case (funcall '{name}) (program-error () :program-error))"),
            ":PROGRAM-ERROR",
        ));
        cases.push((
            format!("(handler-case ({name} 1) (type-error (e) (type-error-datum e)))"),
            "1",
        ));
        cases.push((
            format!("(handler-case ({name} (make-instance 'other)) (type-error () :type-error))"),
            ":TYPE-ERROR",
        ));
    }
    let cases: Vec<(&str, &str)> = cases
        .iter()
        .map(|(form, expected)| (form.as_str(), *expected))
        .collect();
    check(&["(defclass other () ())"], &cases);
}
