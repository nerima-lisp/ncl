//! End-to-end tests for the pathname, condition, and environment functions.

#[path = "common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use common::{CliEvalCase, assert_ncl_eval_cases};

fn cases(table: &[(&str, &str, &str)]) -> Vec<CliEvalCase> {
    table
        .iter()
        .map(|(name, source, expected)| CliEvalCase::new(*name, *source, *expected))
        .collect()
}

/// An empty directory that only this test uses.
fn scratch(label: &str) -> std::io::Result<PathBuf> {
    let directory = std::env::temp_dir().join(format!("ncl-e2e-{label}-{}", std::process::id()));
    if directory.exists() {
        std::fs::remove_dir_all(&directory)?;
    }
    std::fs::create_dir_all(&directory)?;
    directory.canonicalize()
}

fn run(source: &str) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_ncl"))
        .args(["--eval", source])
        .stdin(Stdio::null())
        .output()
}

#[test]
fn wild_matching_and_translation_on_physical_pathnames() {
    assert_ncl_eval_cases(&cases(&[
        (
            "wild-fields",
            r#"(list (wild-pathname-p "*.lisp" :name) (wild-pathname-p "*.lisp" :type)
                     (wild-pathname-p "a/*/b" :directory) (wild-pathname-p "x" :host)
                     (wild-pathname-p "x" :version) (wild-pathname-p "x" :device))"#,
            "(T NIL T NIL NIL NIL)",
        ),
        (
            "wild-whole",
            r#"(list (wild-pathname-p "a/*.lisp") (wild-pathname-p "a/b.lisp"))"#,
            "(T NIL)",
        ),
        (
            "wild-bad-field",
            r#"(handler-case (wild-pathname-p "x" :bogus) (type-error () :type-error))"#,
            ":TYPE-ERROR",
        ),
        (
            "match",
            r#"(list (pathname-match-p "a/b.lisp" "a/*.lisp") (pathname-match-p "a/b.c" "a/*.lisp")
                     (pathname-match-p "x/y/z.c" "x/**/z.c"))"#,
            "(T NIL T)",
        ),
        (
            "translate-type",
            r#"(let ((p (translate-pathname "a/foo.lisp" "a/*.lisp" "b/*.fasl")))
                 (list (pathname-name p) (pathname-type p)))"#,
            r#"("foo" "fasl")"#,
        ),
        (
            "translate-inferiors",
            r#"(pathname-match-p (translate-pathname "x/y/z/f.c" "x/**/*.c" "w/**/*.o") "w/y/z/f.o")"#,
            "T",
        ),
        (
            "translate-partial-wildcard",
            r#"(pathname-name (translate-pathname "abc.c" "a*.c" "z*.c"))"#,
            r#""zbc""#,
        ),
        (
            "translate-mismatch",
            r#"(handler-case (translate-pathname "a.c" "*.lisp" "*.fasl") (file-error () :file-error))"#,
            ":FILE-ERROR",
        ),
        (
            "enough",
            r#"(list (enough-namestring "/a/b/c.d" "/a/") (enough-namestring "/x/y" "/a/")
                     (let ((*default-pathname-defaults* (pathname "/a/")))
                       (enough-namestring "/a/b.c"))
                     (stringp (enough-namestring "c.d")))"#,
            r#"("b/c.d" "/x/y" "b.c" T)"#,
        ),
        (
            "wild-versions",
            r#"(list (wild-pathname-p (make-pathname :name "x" :version :wild) :version)
                     (wild-pathname-p (make-pathname :name "x" :version :newest) :version)
                     (wild-pathname-p (make-pathname :name "x" :version 3) :version)
                     (wild-pathname-p (make-pathname :name "x" :version 1180591620717411303424)
                                      :version))"#,
            "(T NIL NIL NIL)",
        ),
    ]));
}

#[test]
fn logical_pathname_translation() {
    assert_ncl_eval_cases(&cases(&[
        (
            "logical-to-physical",
            r#"(progn
                 (setf (logical-pathname-translations "E2EHOST") '(("**;*.*" "/e2e/**/*.*")))
                 (pathname-match-p (translate-logical-pathname "E2EHOST:A;B.TXT") "/e2e/a/b.txt"))"#,
            "T",
        ),
        (
            "logical-to-logical",
            r#"(progn
                 (setf (logical-pathname-translations "E2EHOST") '(("**;*.*" "/e2e/**/*.*")))
                 (pathname-match-p
                  (translate-pathname "E2EHOST:A;B.LISP" "E2EHOST:A;*.LISP" "E2EHOST:C;*.FASL")
                  "E2EHOST:C;B.FASL"))"#,
            "T",
        ),
        (
            "logical-queries",
            r#"(progn
                 (setf (logical-pathname-translations "E2EHOST") '(("**;*.*" "/e2e/**/*.*")))
                 (list (wild-pathname-p "E2EHOST:*.LISP")
                       (stringp (enough-namestring "E2EHOST:A;B"))
                       (load-logical-pathname-translations "E2EHOST")))"#,
            "(T T NIL)",
        ),
        (
            "logical-unmatched",
            r#"(progn
                 (setf (logical-pathname-translations "E2EHOST") '(("*.TXT" "/e2e/*.txt")))
                 (handler-case (translate-logical-pathname "E2EHOST:A;B.LISP")
                   (file-error () :file-error)))"#,
            ":FILE-ERROR",
        ),
        (
            "logical-from-object",
            r#"(progn
                 (setf (logical-pathname-translations "OBJHOST") '(("**;*.*" "/e2e/**/*.*")))
                 (setf (logical-pathname-translations "OBJHOST")
                       (list (list (logical-pathname "OBJHOST:**;*.*") "/e2e/**/*.*")))
                 (pathname-match-p (translate-logical-pathname "OBJHOST:A;B.TXT") "/e2e/a/b.txt"))"#,
            "T",
        ),
        (
            "logical-from-with-host",
            r#"(progn
                 (setf (logical-pathname-translations "COLHOST") '(("**;*.*" "/e2e/**/*.*")))
                 (setf (logical-pathname-translations "COLHOST")
                       '(("COLHOST:**;*.*" "/e2e/**/*.*")))
                 (pathname-match-p (translate-logical-pathname "COLHOST:A;B.TXT") "/e2e/a/b.txt"))"#,
            "T",
        ),
        (
            "logical-loop",
            r#"(progn
                 (setf (logical-pathname-translations "LOOPHOST") '(("**;*.*" "LOOPHOST:**;*.*")))
                 (handler-case (translate-logical-pathname "LOOPHOST:A;B.C")
                   (file-error () :limit)))"#,
            ":LIMIT",
        ),
        (
            "logical-of-a-stream",
            "(handler-case (logical-pathname *standard-input*) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
        (
            "physical-is-unchanged",
            r#"(let ((p (pathname "a/b")))
                 (list (eq p (translate-logical-pathname p))
                       (pathname-name (translate-logical-pathname "a/b"))))"#,
            r#"(T "b")"#,
        ),
        (
            "load-unknown-host",
            r#"(list (handler-case (load-logical-pathname-translations "NOSUCHHOST")
                       (file-error () :file-error))
                     (handler-case (load-logical-pathname-translations 3)
                       (type-error () :type-error)))"#,
            "(:FILE-ERROR :TYPE-ERROR)",
        ),
    ]));
}

#[test]
fn file_operations_on_a_scratch_directory() -> std::io::Result<()> {
    let directory = scratch("files")?;
    let root = directory.display();
    std::fs::write(directory.join("old.txt"), "x")?;
    std::fs::write(directory.join("plain"), "x")?;
    let table = [
        (
            "ensure",
            format!(
                r#"(list (multiple-value-bind (p new) (ensure-directories-exist "{root}/made/f")
                           (if p new :none))
                         (multiple-value-bind (p new) (ensure-directories-exist "{root}/made/f")
                           (if p new :none)))"#
            ),
            "(T NIL)",
        ),
        (
            "ensure-verbose",
            format!(
                r#"(< 0 (length (with-output-to-string (*standard-output*)
                                 (ensure-directories-exist (pathname "{root}/loud/f") :verbose t))))"#
            ),
            "T",
        ),
        (
            "ensure-errors",
            format!(
                r#"(list (handler-case (ensure-directories-exist "{root}/*/f")
                           (file-error (c) (if (file-error-pathname c) :wild)))
                         (handler-case (ensure-directories-exist "{root}/plain/sub/f")
                           (file-error () :blocked)))"#
            ),
            "(:WILD :BLOCKED)",
        ),
        (
            "author",
            format!(
                r#"(list (let ((a (file-author "{root}/plain"))) (if a (stringp a) t))
                         (handler-case (file-author "{root}/absent") (file-error () :absent))
                         (handler-case (file-author "{root}/*") (file-error () :wild)))"#
            ),
            "(T :ABSENT :WILD)",
        ),
        (
            "rename",
            format!(
                r#"(list (multiple-value-bind (new old true) (rename-file "{root}/old.txt" "new")
                           (list (pathname-name new) (pathname-name old) (pathname-name true)))
                         (handler-case (rename-file "{root}/old.txt" "other")
                           (file-error () :gone)))"#
            ),
            r#"(("new" "old" "new") :GONE)"#,
        ),
        (
            "rename-into-a-missing-directory",
            format!(
                r#"(handler-case (rename-file "{root}/plain" "{root}/absent/x")
                     (file-error () :no-directory))"#
            ),
            ":NO-DIRECTORY",
        ),
        (
            "not-a-condition",
            "(handler-case (file-error-pathname 3) (type-error () :type-error))".to_owned(),
            ":TYPE-ERROR",
        ),
        ("home", "(if (user-homedir-pathname) t nil)".to_owned(), "T"),
    ];
    let cases = table
        .into_iter()
        .map(|(name, source, expected)| CliEvalCase::new(name, source, expected))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
    std::fs::remove_dir_all(directory)
}

#[test]
fn restarts_and_debugger_entry() {
    assert_ncl_eval_cases(&cases(&[
        (
            "interactive",
            "(restart-case (invoke-restart-interactively 'r)
               (r (x) :interactive (lambda () (list 5)) x))",
            "5",
        ),
        (
            "interactive-by-object",
            "(restart-case (invoke-restart-interactively (find-restart 'r)) (r () :done))",
            ":DONE",
        ),
        (
            "associated",
            "(let ((c1 (make-condition 'simple-error)) (c2 (make-condition 'simple-error)))
               (restart-case
                   (list (with-condition-restarts c1 (list (find-restart 'r))
                           (list (if (find-restart 'r c1) t nil)
                                 (if (find-restart 'r c2) t nil)
                                 (if (member (find-restart 'r) (compute-restarts c2)) t nil)))
                         (if (find-restart 'r c2) t nil))
                 (r () nil)))",
            "((T NIL NIL) T)",
        ),
        (
            "dissociated-on-exit",
            "(let ((c1 (make-condition 'simple-error)) (c2 (make-condition 'simple-error)))
               (restart-case
                   (progn (catch 'k
                            (with-condition-restarts c1 (list (find-restart 'r)) (throw 'k 1)))
                          (if (find-restart 'r c2) t nil))
                 (r () nil)))",
            "T",
        ),
        (
            "debugger-hook",
            "(list *debugger-hook*
                   (block b
                     (let ((*debugger-hook* (lambda (c h) (return-from b :hooked))))
                       (invoke-debugger (make-condition 'simple-error)))))",
            "(NIL :HOOKED)",
        ),
        (
            "debugger-hook-by-name",
            "(progn
               (defun e2e-hook (c h) (throw 'e2e-hook :by-name))
               (catch 'e2e-hook
                 (let ((*debugger-hook* 'e2e-hook))
                   (invoke-debugger (make-condition 'simple-error)))))",
            ":BY-NAME",
        ),
        (
            "interactive-unknown-name",
            "(handler-case (invoke-restart-interactively 'no-such-restart)
               (control-error () :absent))",
            ":ABSENT",
        ),
    ]));
}

#[test]
fn unhandled_debugger_entry_reports_and_fails() -> std::io::Result<()> {
    for (source, report) in [
        (r#"(break "boom ~a" 1)"#, "boom"),
        ("(break)", "Break"),
        (
            r#"(invoke-debugger (make-condition 'simple-error :format-control "dbg-report"))"#,
            "dbg-report",
        ),
        (
            r#"(let ((*debugger-hook* (lambda (c h) nil)))
                 (invoke-debugger (make-condition 'simple-error :format-control "after-hook")))"#,
            "after-hook",
        ),
    ] {
        let output = run(source)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{source}");
        assert!(stderr.contains(report), "{source}: {stderr}");
    }
    Ok(())
}

#[test]
fn environment_macros_and_function_lambda_expression() {
    assert_ncl_eval_cases(&cases(&[
        (
            "compilation-unit",
            "(list (with-compilation-unit () 1 2)
                   (multiple-value-list (with-compilation-unit (:override t) (values 1 2))))",
            "(2 (1 2))",
        ),
        (
            "time",
            "(let* (v
                    (out (with-output-to-string (*trace-output*)
                           (setq v (multiple-value-list (time (values 1 2)))))))
               (list v (< 0 (length out))))",
            "((1 2) T)",
        ),
        (
            "trace",
            "(progn
               (defun e2e-traced (x) (* x 2))
               (let* (value
                      listed
                      (out (with-output-to-string (*trace-output*)
                             (trace e2e-traced)
                             (trace e2e-traced)
                             (setq listed (length (trace)))
                             (setq value (e2e-traced 3))
                             (untrace e2e-traced))))
                 (list value listed (trace) (< 0 (length out)))))",
            "(6 1 NIL T)",
        ),
        (
            "untrace-all",
            "(progn
               (defun e2e-traced (x) x)
               (trace e2e-traced)
               (untrace)
               (list (trace) (e2e-traced 1)))",
            "(NIL 1)",
        ),
        (
            "lambda-expression",
            "(list (multiple-value-list (function-lambda-expression #'car))
                   (handler-case (function-lambda-expression 3) (type-error () :type-error)))",
            "((NIL T NIL) :TYPE-ERROR)",
        ),
    ]));
}

#[test]
fn a_missing_home_directory_is_nil() -> std::io::Result<()> {
    for home in [None, Some("")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ncl"));
        command
            .args([
                "--eval",
                r#"(write-string (if (user-homedir-pathname) "found" "missing"))"#,
            ])
            .stdin(Stdio::null())
            .env_remove("HOME");
        if let Some(home) = home {
            command.env("HOME", home);
        }
        let output = command.output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{home:?}");
        assert!(stdout.contains("missing"), "{home:?}: {stdout}");
    }
    Ok(())
}

#[test]
fn end_of_file_reports_the_stream() {
    assert_ncl_eval_cases(&cases(&[
        (
            "eof-errors",
            r#"(list (handler-case (read-line (make-string-input-stream ""))
                       (end-of-file (c) (streamp (stream-error-stream c))))
                     (handler-case (peek-char nil (make-string-input-stream ""))
                       (end-of-file (c) (streamp (stream-error-stream c))))
                     (handler-case (read-char-no-hang (make-string-input-stream ""))
                       (end-of-file (c) (streamp (stream-error-stream c)))))"#,
            "(T T T)",
        ),
        (
            "eof-byte",
            r#"(with-open-file (s "/dev/null" :element-type '(unsigned-byte 8))
                 (handler-case (read-byte s)
                   (end-of-file (c) (eq s (stream-error-stream c)))))"#,
            "T",
        ),
        (
            "stream-error-stream-of-a-non-condition",
            "(handler-case (stream-error-stream 3) (type-error () :type-error))",
            ":TYPE-ERROR",
        ),
    ]));
}

#[test]
fn standard_input_supplies_characters_lines_and_bytes() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ncl"));
    command.args([
        "--eval",
        r#"(format t "~S" (list (read-char) (read-line) (read-byte *standard-input*)
                                (read-char nil nil :eof) (read-line nil nil :eof)
                                (read-byte *standard-input* nil :eof)))"#,
    ]);
    let output = common::run_command_with_stdin(&mut command, b"xab\nc");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains(r#"(#\x "ab" 99 :EOF :EOF :EOF)"#),
        "{stdout}"
    );
}
