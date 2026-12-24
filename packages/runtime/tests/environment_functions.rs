//! `DESCRIBE`, `INSPECT`, `DISASSEMBLE`, `ROOM`, `ED`, `DRIBBLE` and the
//! questions asked on `*QUERY-IO*`.

use ncl_runtime::Runtime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn assert_session(cases: &[(&str, &str)]) -> TestResult {
    let mut runtime = Runtime::new()?;
    for (form, expected) in cases {
        let value = runtime
            .eval(form)
            .map_err(|error| format!("{form}: {error}"))?;
        assert_eq!(runtime.format_result(value), *expected, "{form}");
    }
    Ok(())
}

#[test]
fn environment_functions_are_external_and_check_their_argument_count() -> TestResult {
    let mut runtime = Runtime::new()?;
    for name in [
        "DESCRIBE",
        "DESCRIBE-OBJECT",
        "INSPECT",
        "DISASSEMBLE",
        "ROOM",
        "ED",
        "DRIBBLE",
        "Y-OR-N-P",
        "YES-OR-NO-P",
    ] {
        let source = format!(
            "(multiple-value-bind (symbol status) (find-symbol \"{name}\" \"COMMON-LISP\") \
               (and (functionp (fdefinition symbol)) status))"
        );
        let value = runtime.eval(&source)?;
        assert_eq!(runtime.format_result(value), ":EXTERNAL", "{name}");
    }
    for form in [
        "(describe)",
        "(describe nil nil nil)",
        "(inspect)",
        "(inspect nil nil)",
        "(disassemble)",
        "(disassemble 'car nil)",
        "(room nil nil)",
        "(ed \"file\" nil)",
        "(dribble \"file\" nil)",
    ] {
        let source = format!("(handler-case (eval '{form}) (program-error () :caught))");
        let value = runtime.eval(&source)?;
        assert_eq!(runtime.format_result(value), ":CAUGHT", "{form}");
    }
    Ok(())
}

#[test]
fn describe_writes_to_the_designated_stream_and_returns_no_values() -> TestResult {
    assert_session(&[
        (
            "(defun described (&rest arguments) \
               (let* ((standard (make-string-output-stream)) \
                      (terminal (make-string-output-stream)) \
                      (*standard-output* standard) \
                      (*terminal-io* (make-two-way-stream (make-string-input-stream \"\") terminal)) \
                      (values (multiple-value-list (apply #'describe arguments)))) \
                 (list values \
                       (plusp (length (get-output-stream-string standard))) \
                       (plusp (length (get-output-stream-string terminal))))))",
            "DESCRIBED",
        ),
        ("(described 1)", "(NIL T NIL)"),
        ("(described 1 nil)", "(NIL T NIL)"),
        ("(described 1 t)", "(NIL NIL T)"),
        (
            "(mapcar #'described (list nil t :key))",
            "((NIL T NIL) (NIL T NIL) (NIL T NIL))",
        ),
        (
            "(plusp (length (with-output-to-string (s) (describe '(1 2) s))))",
            "T",
        ),
        (
            "(let ((text (with-output-to-string (s) (describe '*print-base* s)))) \
               (list (not (null (search \"*PRINT-BASE*\" text))) \
                     (not (null (search \"Value: 10\" text)))))",
            "(T T)",
        ),
        (
            "(loop for (name kind) in '((car \"function\") (when \"macro\") (if \"special operator\")) \
                   always (search kind (with-output-to-string (s) (describe name s))) \
                   finally (return :named))",
            ":NAMED",
        ),
        (
            "(progn (defclass described-class () ((slot :initarg :slot))) \
                    (defmethod describe-object ((object described-class) stream) \
                      (format stream \"slot ~A\" (slot-value object 'slot))) \
                    (with-output-to-string (s) (describe (make-instance 'described-class :slot 3) s)))",
            "\"slot 3\"",
        ),
        (
            "(plusp (length (with-output-to-string (*standard-output*) (inspect 1))))",
            "T",
        ),
    ])
}

#[test]
fn disassemble_accepts_functions_names_and_lambda_expressions() -> TestResult {
    assert_session(&[
        (
            "(defun disassembled (designator) \
               (let (value) \
                 (list (plusp (length (with-output-to-string (*standard-output*) \
                                        (setq value (disassemble designator))))) \
                       value)))",
            "DISASSEMBLED",
        ),
        ("(disassembled 'car)", "(T NIL)"),
        ("(disassembled 'when)", "(T NIL)"),
        ("(disassembled #'car)", "(T NIL)"),
        ("(disassembled '(lambda (x) x))", "(T NIL)"),
        (
            "(progn (defun (setf gaps-place) (value cell) (setf (car cell) value)) \
                    (disassembled '(setf gaps-place)))",
            "(T NIL)",
        ),
        (
            "(mapcar (lambda (datum) \
                       (handler-case (disassemble datum) \
                         (type-error (c) \
                           (and (equal datum (type-error-datum c)) \
                                (not (typep datum (type-error-expected-type c))))))) \
                     '(1 \"car\" (setf) (setf 1) (car)))",
            "(T T T T T)",
        ),
        (
            "(handler-case (disassemble 'gaps-undefined) (undefined-function () :caught))",
            ":CAUGHT",
        ),
    ])
}

#[test]
fn room_reports_and_ed_signals_that_there_is_no_editor() -> TestResult {
    assert_session(&[
        (
            "(loop for arguments in '(() (nil) (:default) (t)) \
                   always (plusp (length (with-output-to-string (*standard-output*) \
                                           (apply #'room arguments)))))",
            "T",
        ),
        ("(handler-case (ed) (error () :caught))", ":CAUGHT"),
    ])
}

#[test]
fn dribble_records_output_and_input_until_it_is_ended() -> TestResult {
    let directory = std::env::temp_dir().join(format!("ncl-dribble-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let transcript = directory.join("transcript");
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(&format!(
        "(let ((*standard-output* (make-string-output-stream)) \
               (*standard-input* (make-string-input-stream (format nil \"typed~%\")))) \
           (dribble {:?}) \
           (write-string \"shown \") \
           (read-line) \
           (list (handler-case (dribble \"second\") (error () :recording)) \
                 (progn (dribble) (write-string \"after\") \
                        (get-output-stream-string *standard-output*)) \
                 (handler-case (dribble) (error () :ended))))",
        transcript.display().to_string()
    ))?;
    let result = runtime.format_result(value);
    let recorded = std::fs::read_to_string(&transcript)?;
    runtime.eval(&format!(
        "(let ((*standard-output* (make-string-output-stream))) \
           (dribble {:?}) (write-string \"again\") (dribble))",
        transcript.display().to_string()
    ))?;
    let extended = std::fs::read_to_string(&transcript)?;
    std::fs::remove_dir_all(&directory)?;
    assert_eq!(result, "(:RECORDING \"shown after\" :ENDED)");
    assert_eq!(recorded, "shown typed\n");
    assert_eq!(extended, "shown typed\nagain");
    Ok(())
}

#[test]
fn questions_repeat_until_a_valid_answer_is_read() -> TestResult {
    assert_session(&[
        (
            "(defun answered (text function &rest arguments) \
               (let* ((output (make-string-output-stream)) \
                      (*query-io* (make-two-way-stream (make-string-input-stream text) output))) \
                 (list (apply function arguments) \
                       (not (null (search \"Remove 3?\" (get-output-stream-string output)))))))",
            "ANSWERED",
        ),
        (
            "(answered (format nil \"maybe~%Y~%\") #'y-or-n-p \"Remove ~D?\" 3)",
            "(T T)",
        ),
        ("(answered (format nil \"n~%\") #'y-or-n-p)", "(NIL NIL)"),
        (
            "(answered (format nil \"y~%yes~%\") #'yes-or-no-p \"Remove ~D?\" 3)",
            "(T T)",
        ),
        (
            "(answered (format nil \" No~C~%\" #\\Return) #'yes-or-no-p)",
            "(NIL NIL)",
        ),
        (
            "(handler-case (answered \"\" #'y-or-n-p) (end-of-file () :caught))",
            ":CAUGHT",
        ),
    ])
}
