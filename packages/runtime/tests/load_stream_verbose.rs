//! `LOAD` progress messages for a stream source (CLHS `LOAD`, `:VERBOSE`).

use ncl_runtime::Runtime;

fn printed(form: &str) -> Result<String, Box<dyn std::error::Error>> {
    let mut runtime = Runtime::new()?;
    let value = runtime.eval(form)?;
    Ok(runtime.format_result(value))
}

fn captured_load(arguments: &str) -> String {
    format!(
        "(with-output-to-string (output) \
           (let ((*standard-output* output)) \
             (with-input-from-string (input \"(princ 42)\") (load input {arguments}))))"
    )
}

fn with_load_verbose(form: &str) -> String {
    format!("(progv (list (intern \"*LOAD-VERBOSE*\" (find-package \"COMMON-LISP\"))) '(t) {form})")
}

#[test]
fn verbose_stream_load_wraps_the_output_in_comment_lines() -> Result<(), Box<dyn std::error::Error>>
{
    let expected = "\"; Loading contents of a stream\n42; Finished loading a stream\n\"";
    assert_eq!(printed(&captured_load(":verbose t"))?, expected);
    assert_eq!(printed(&with_load_verbose(&captured_load("")))?, expected);
    Ok(())
}

#[test]
fn quiet_stream_load_writes_only_the_loaded_output() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(printed(&captured_load(""))?, "\"42\"");
    assert_eq!(
        printed(&with_load_verbose(&captured_load(":verbose nil")))?,
        "\"42\""
    );
    Ok(())
}

#[test]
fn verbose_stream_load_returns_true_and_restores_the_load_bindings()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        printed(
            "(let* ((package *package*) \
                    (loaded (let ((*standard-output* (make-string-output-stream))) \
                              (with-input-from-string \
                                  (input \"(setq *package* (find-package \\\"KEYWORD\\\"))\") \
                                (load input :verbose t))))) \
               (list loaded (eq package *package*)))"
        )?,
        "(T T)"
    );
    Ok(())
}

#[test]
fn failed_verbose_stream_load_does_not_report_completion() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(
        printed(
            "(with-output-to-string (output) \
               (let ((*standard-output* output)) \
                 (with-input-from-string (input \"(error \\\"stop\\\")\") \
                   (handler-case (load input :verbose t) \
                     (error (condition) (princ condition))))))"
        )?,
        "\"; Loading contents of a stream\nstop\""
    );
    Ok(())
}

#[test]
fn verbose_stream_load_signals_when_a_progress_line_cannot_be_written()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        printed(
            "(list (handler-case \
                       (with-input-from-string (input \"(setq progress-probe t)\") \
                         (let ((*standard-output* (make-string-input-stream \"\"))) \
                           (load input :verbose t))) \
                       (error () :rejected)) \
                     (boundp 'progress-probe))"
        )?,
        "(:REJECTED NIL)"
    );
    assert_eq!(
        printed(
            "(list (handler-case \
                       (with-input-from-string \
                           (input \"(setq *standard-output* (make-string-input-stream \\\"\\\")) \
                                    (setq progress-probe t)\") \
                         (let ((*standard-output* (make-string-output-stream))) \
                           (load input :verbose t))) \
                       (error () :rejected)) \
                     (boundp 'progress-probe))"
        )?,
        "(:REJECTED T)"
    );
    Ok(())
}
