//! Repeated `CLOSE` and the condition type of `OPEN` failures.

use ncl_runtime::Runtime;

#[test]
fn closing_a_closed_stream_succeeds_and_open_failures_are_file_errors() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let directory = std::env::temp_dir().join(format!("ncl-open-errors-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap_or_else(|error| panic!("fixture: {error}"));
    let existing = directory.join("existing");
    std::fs::write(&existing, "x").unwrap_or_else(|error| panic!("fixture: {error}"));
    let existing = existing.display();
    let missing = directory.join("missing").display().to_string();
    let nested = directory.join("missing/child").display().to_string();

    let mut sources = vec![format!(
        "(let ((stream (open \"{existing}\")))
           (if (and (close stream) (close stream)) 1 0))"
    )];
    for form in [
        format!("(open \"{missing}\")"),
        format!("(open \"{missing}\" :direction :io :if-does-not-exist :error)"),
        format!("(open \"{missing}\" :direction :probe :if-does-not-exist :error)"),
        format!("(open \"{missing}\" :direction :output :if-does-not-exist :error)"),
        format!("(open \"{existing}\" :direction :output :if-exists :error)"),
        format!("(open \"{nested}\" :direction :output)"),
    ] {
        sources.push(format!("(handler-case (progn {form} 0) (file-error () 1))"));
    }

    for source in sources {
        let value = runtime
            .eval(&source)
            .unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(value.as_fixnum(), Some(1), "{source}");
    }
    std::fs::remove_dir_all(&directory).unwrap_or_else(|error| panic!("cleanup: {error}"));
}

#[test]
fn file_position_on_a_string_output_stream_keeps_the_position() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let source = "(let ((out (make-string-output-stream)))
                    (write-string \"hello\" out)
                    (if (and (file-position out :end)
                             (eql (file-position out) 5)
                             (not (file-position out :start))
                             (not (file-position out 1))
                             (file-position out 5)
                             (eql (file-position out) 5)
                             (progn (write-char #\\! out) (eql (file-position out) 6))
                             (equal (get-output-stream-string out) \"hello!\")
                             (file-position out :start))
                        1 0))";
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(value.as_fixnum(), Some(1), "{source}");
}
