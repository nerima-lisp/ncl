//! `APROPOS`, `*FEATURES*`, host descriptions, `PROVIDE`, and `REQUIRE`.

use std::{fs, path::PathBuf};

use crate::Runtime;

fn assert_true(runtime: &mut Runtime, source: &str) {
    let value = runtime
        .eval(source)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    assert_eq!(runtime.format_result(value), "T", "{source}");
}

fn runtime() -> Runtime {
    Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"))
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str, contents: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ncl-{name}-{}.lisp", std::process::id()));
        fs::write(&path, contents).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        Self(path)
    }

    fn lisp(&self) -> String {
        format!("{:?}", self.0.to_string_lossy())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn features_variable_agrees_with_the_reader() {
    let mut runtime = runtime();
    for source in [
        "(if (member :ncl *features*) t nil)",
        "(if (member :common-lisp *features*) t nil)",
        "(if (member :ansi-cl *features*) t nil)",
        "(eq #+ncl t #-ncl nil t)",
        "(if #+(and unix (or darwin linux) (or arm64 x86-64)) t #-unix nil t nil)",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn host_descriptions_are_strings_or_nil() {
    let mut runtime = runtime();
    for name in [
        "lisp-implementation-type",
        "lisp-implementation-version",
        "machine-type",
        "software-type",
    ] {
        assert_true(&mut runtime, &format!("(stringp ({name}))"));
    }
    for name in [
        "machine-version",
        "machine-instance",
        "software-version",
        "short-site-name",
        "long-site-name",
    ] {
        assert_true(&mut runtime, &format!("(null ({name}))"));
    }
}

#[test]
fn apropos_list_searches_names_without_regard_to_case() {
    let mut runtime = runtime();
    runtime
        .eval(
            "(defpackage \"APROPOS-BASE\" (:export \"ZQX-SHARED\")) \
             (intern \"ZQX-HIDDEN\" \"APROPOS-BASE\") \
             (defpackage \"APROPOS-USER\" (:use \"APROPOS-BASE\")) \
             (intern \"ZQX-LOCAL\" \"APROPOS-USER\")",
        )
        .unwrap_or_else(|error| panic!("packages: {error}"));
    for source in [
        "(= (length (apropos-list \"zqx-\")) 3)",
        "(= (length (apropos-list 'zqx- \"APROPOS-USER\")) 2)",
        "(= (length (apropos-list \"ZQX-\" (find-package \"APROPOS-BASE\"))) 2)",
        "(= (length (apropos-list \"ZQX-SHARED\" nil)) 1)",
        "(null (apropos-list \"no symbol contains this\"))",
        "(null (multiple-value-list (apropos \"no symbol contains this\")))",
        "(let ((out (make-string-output-stream))) \
           (let ((*standard-output* out)) (apropos \"zqx-local\")) \
           (if (search \"ZQX-LOCAL\" (get-output-stream-string out)) t nil))",
        "(handler-case (progn (apropos-list 1) nil) (type-error () t))",
        "(handler-case (progn (apropos-list \"a\" \"NO-SUCH-PACKAGE\") nil) (type-error () t))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn provide_records_each_module_once() {
    let mut runtime = runtime();
    for source in [
        "(progn (provide \"one\") (provide 'two) (provide \"one\") (provide #\\c) t)",
        "(equal *modules* '(\"c\" \"TWO\" \"one\"))",
        "(null (require \"one\"))",
        "(handler-case (progn (provide 1) nil) (type-error () t))",
        "(handler-case (progn (require \"absent\") nil) (error () t))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn require_loads_the_given_pathnames_until_the_module_is_provided() {
    let first = Scratch::new("require-first", "(defvar *required-first* t)");
    let second = Scratch::new("require-second", "(provide \"wanted\")");
    let mut runtime = runtime();
    for source in [
        format!(
            "(progn (require \"wanted\" (list {} {})) t)",
            first.lisp(),
            second.lisp()
        ),
        "*required-first*".to_owned(),
        "(if (member \"wanted\" *modules* :test #'string=) t nil)".to_owned(),
        format!("(progn (require \"other\" {}) t)", second.lisp()),
        "(handler-case (progn (require \"missing\" \"/no/such/module.lisp\") nil) \
           (file-error () t))"
            .to_owned(),
    ] {
        assert_true(&mut runtime, &source);
    }
}

#[test]
fn load_reads_forms_from_a_string_stream() {
    let mut runtime = runtime();
    for source in [
        "(with-input-from-string (s \"(defvar *from-stream* (list *load-pathname* *load-truename*))\") \
           (load s))",
        "(equal *from-stream* '(nil nil))",
        "(handler-case \
           (with-input-from-string (s \"(car 1)\") (load s) nil) \
           (type-error () t))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn load_keywords_follow_the_common_lisp_argument_rules() {
    let empty = Scratch::new("load-keywords", "");
    let file = empty.lisp();
    let mut runtime = runtime();
    for source in [
        format!("(load {file} :verbose nil :verbose t)"),
        format!("(load {file} :unknown 1 :allow-other-keys t)"),
        format!("(handler-case (progn (load {file} :unknown 1) nil) (program-error () t))"),
        format!("(handler-case (progn (load {file} :verbose) nil) (error () t))"),
        format!("(handler-case (progn (compile-file {file} :unknown 1) nil) (program-error () t))"),
        format!(
            "(handler-case (progn (compile-file {file} :external-format :ebcdic) nil) (error () t))"
        ),
    ] {
        assert_true(&mut runtime, &source);
    }
}

#[test]
fn compile_file_writes_the_requested_output_file() {
    let source = Scratch::new("compile-output", "(defvar *compiled-output* t)");
    let output = Scratch(
        source
            .0
            .with_file_name(format!("ncl-compile-target-{}.fasl", std::process::id())),
    );
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        &format!(
            "(if (probe-file (compile-file {} :output-file {} :verbose t)) t nil)",
            source.lisp(),
            output.lisp()
        ),
    );
    assert!(output.0.is_file());
}

#[test]
fn compile_file_keeps_the_condition_of_a_failing_form() {
    let source = Scratch::new(
        "compile-type-error",
        "(eval-when (:compile-toplevel) (car 1))",
    );
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        &format!(
            "(handler-case (progn (compile-file {}) nil) (type-error () t))",
            source.lisp()
        ),
    );
}
