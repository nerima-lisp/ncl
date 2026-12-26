//! `APROPOS`, `*FEATURES*`, host descriptions, `PROVIDE`, and `REQUIRE`.

use std::{fs, path::PathBuf};

use ncl_object::{HeapRootedWord, ObjectError, StorageCondition, Word};

use crate::Runtime;
use crate::file_environment::signal::{TypeAtom, signal_file_error, type_error};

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
        format!("(handler-case (progn (load {file} :verbose) nil) (program-error () t))"),
        format!(
            "(handler-case (progn (load {file} :verbose nil :print) nil) (program-error () t))"
        ),
        "(handler-case (progn (load) nil) (error () t))".to_owned(),
        format!("(handler-case (progn (compile-file {file} :unknown 1) nil) (program-error () t))"),
        format!(
            "(handler-case (progn (compile-file {file} :external-format :ebcdic) nil) (error () t))"
        ),
    ] {
        assert_true(&mut runtime, &source);
    }
}

#[test]
fn compile_file_reports_deferred_errors_and_loads_later_forms() {
    let source = Scratch::new(
        "compile-deferred-loop",
        "(defun deferred-loop () (loop for x from 1 for x from 2))\n(defvar *after-deferred-loop* 42)",
    );
    let output = Scratch(source.0.with_extension("fasl"));
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        &format!(
            "(handler-case (progn (load {}) nil) (program-error () t))",
            source.lisp()
        ),
    );
    assert_true(
        &mut runtime,
        &format!(
            "(multiple-value-bind (path warnings failure) (compile-file {}) (and path warnings failure))",
            source.lisp()
        ),
    );
    assert_true(&mut runtime, &format!("(load {})", output.lisp()));
    assert_true(&mut runtime, "(= *after-deferred-loop* 42)");
    assert_true(
        &mut runtime,
        "(handler-case (progn (deferred-loop) nil) (program-error () t))",
    );
}

#[test]
fn fasl_retains_a_macro_error_when_a_later_expansion_would_succeed() {
    let source = Scratch::new(
        "compile-stateful-macro",
        "(defun stateful-compiled () (fail-once))",
    );
    let output = Scratch(source.0.with_extension("fasl"));
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        "(progn (defvar *expansion-count* 0) (defmacro fail-once () (if (= (incf *expansion-count*) 1) (error \"first expansion\") 42)) t)",
    );
    assert_true(
        &mut runtime,
        &format!(
            "(multiple-value-bind (path warnings failure) (compile-file {}) (and path warnings failure))",
            source.lisp()
        ),
    );
    assert_true(&mut runtime, &format!("(load {})", output.lisp()));
    assert_true(
        &mut runtime,
        "(handler-case (progn (stateful-compiled) nil) (error () t))",
    );
}

#[test]
fn compile_file_without_errors_returns_nil_flags() {
    let source = Scratch::new("compile-clean-flags", "(defvar *compile-clean-flags* 42)");
    let _output = Scratch(source.0.with_extension("fasl"));
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        &format!(
            "(multiple-value-bind (path warnings failure) (compile-file {}) (and path (null warnings) (null failure)))",
            source.lisp()
        ),
    );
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
fn compile_file_translates_a_logical_output_file() {
    let source = Scratch::new("compile-logical-output", "(defvar *compiled-logical* t)");
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        "(progn (setf (logical-pathname-translations \"H\") \
                  '((\"**;*.*.*\" \"/no/such/directory/**/*.*\"))) t)",
    );
    assert_true(
        &mut runtime,
        &format!(
            "(handler-case \
               (progn (compile-file {} :output-file (logical-pathname \"H:LOGOUT.FASL\")) nil) \
               (file-error () t))",
            source.lisp()
        ),
    );
    assert!(!source.0.with_file_name("H:LOGOUT.FASL").exists());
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

#[test]
fn apropos_checks_its_designators() {
    let mut runtime = runtime();
    for source in [
        "(if (member 'car (apropos-list #\\c (find-package :common-lisp))) t nil)",
        "(if (member 'car (apropos-list :car nil)) t nil)",
        "(null (apropos-list nil \"KEYWORD\"))",
        "(equal (apropos-list \"APROPOS\" \"COMMON-LISP\") \
                (apropos-list (make-array 9 :element-type 'character :fill-pointer 7 \
                                            :initial-contents \"APROPOSxx\") \
                              \"COMMON-LISP\"))",
        "(null (apropos \"no-such-symbol-name-anywhere\" :common-lisp))",
        "(handler-case (progn (apropos-list 42) nil) (type-error () t))",
        "(handler-case (progn (apropos-list \"a\" 42) nil) (type-error () t))",
        "(handler-case (progn (apropos-list \"a\" \"NO-SUCH-PACKAGE\") nil) (type-error () t))",
        "(handler-case (progn (apropos 42) nil) (type-error () t))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn modules_accept_string_designators_and_pathname_lists() {
    let first = Scratch::new("module-first", "(provide \"first-module\")");
    let second = Scratch::new("module-second", "(provide :second-module)");
    let mut runtime = runtime();
    for source in [
        "(provide #\\z)".to_owned(),
        "(progn (provide 'z-symbol) (provide 'z-symbol) (= 1 (count \"Z-SYMBOL\" *modules* :test #'string=)))".to_owned(),
        "(progn (push 42 *modules*) (null (require #\\z)))".to_owned(),
        format!(
            "(null (require \"first-module\" (list {} {})))",
            first.lisp(),
            second.lisp()
        ),
        "(if (member \"SECOND-MODULE\" *modules* :test #'string=) t nil)".to_owned(),
        "(progn (provide (make-array 5 :element-type 'character :fill-pointer 3 \
                                       :initial-contents \"FOOxx\")) \
                (if (member \"FOO\" *modules* :test #'string=) t nil))"
            .to_owned(),
        "(null (require (make-array 3 :element-type 'character :adjustable t \
                                     :initial-contents \"FOO\")))"
            .to_owned(),
        "(handler-case (progn (require 42) nil) (type-error () t))".to_owned(),
        "(handler-case (progn (provide 42) nil) (type-error () t))".to_owned(),
        "(handler-case (progn (require \"absent-module\") nil) (error () t))".to_owned(),
        "(handler-case (progn (require \"absent-module\" 42) nil) (error () t))".to_owned(),
        "(handler-case (progn (require \"absent-module\" (list 42)) nil) (error () t))".to_owned(),
    ] {
        assert_true(&mut runtime, &source);
    }
}

#[test]
fn compile_file_reports_unusable_files_and_options() {
    let source = Scratch::new("compile-options", "(defvar *compile-options* t)");
    let file = source.lisp();
    let merged = Scratch(
        source
            .0
            .with_file_name(format!("ncl-compile-untyped-{}.fasl", std::process::id())),
    );
    let untyped = format!("{:?}", merged.0.with_extension("").to_string_lossy());
    let default = Scratch(source.0.with_extension("fasl"));
    let mut runtime = runtime();
    for form in [
        "(compile-file \"/no/such/source.lisp\")".to_owned(),
        format!("(compile-file {file} :output-file \"/no/such/directory/out.fasl\")"),
    ] {
        assert_true(
            &mut runtime,
            &format!("(handler-case (progn {form} nil) (file-error () t))"),
        );
    }
    assert_true(
        &mut runtime,
        "(equal \"/no/such/source.lisp\" \
                (handler-case (compile-file \"/no/such/source.lisp\") \
                  (file-error (condition) (file-error-pathname condition))))",
    );
    assert_true(
        &mut runtime,
        &format!(
            "(equal \"/no/such/directory/out.fasl\" \
                    (handler-case \
                        (compile-file {file} :output-file \"/no/such/directory/out.fasl\") \
                      (file-error (condition) (namestring (file-error-pathname condition)))))"
        ),
    );
    for form in [
        "(compile-file 42)".to_owned(),
        format!("(compile-file {file} :output-file 42)"),
        format!("(compile-file {file} :external-format 42)"),
        format!("(compile-file {file} :verbose)"),
    ] {
        assert_true(
            &mut runtime,
            &format!("(handler-case (progn {form} nil) (error () t))"),
        );
    }
    for form in [
        format!("(compile-file {file} :output-file nil :external-format :default)"),
        format!("(compile-file {file} :output-file {untyped})"),
    ] {
        assert_true(&mut runtime, &format!("(if {form} t nil)"));
    }
    assert!(default.0.is_file());
    assert!(merged.0.is_file());
}

#[test]
fn load_from_a_stream_prints_values_and_rejects_bad_keywords() {
    let mut runtime = runtime();
    for source in [
        "(with-input-from-string (s \"(list 1) 2\") (load s :print t :verbose t))",
        "(with-input-from-string (s \"\") (load s))",
        "(handler-case (progn (load \"a.lisp\" 1 2) nil) (program-error () t))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn apropos_list_finds_a_symbol_interned_in_a_package_that_uses_nothing() {
    let mut runtime = runtime();
    for source in [
        "(progn (eval `(defpackage ,\"APROPOS-ALONE\" (:use))) (intern \"FOO\" \"APROPOS-ALONE\") t)",
        "(equal (apropos-list \"F\" \"APROPOS-ALONE\") (list (find-symbol \"FOO\" \"APROPOS-ALONE\")))",
        "(equal (apropos-list :|OO| (find-package \"APROPOS-ALONE\")) (list (find-symbol \"FOO\" \"APROPOS-ALONE\")))",
    ] {
        assert_true(&mut runtime, source);
    }
}

#[test]
fn compile_file_output_is_relative_to_the_input_directory() {
    let root = std::env::temp_dir().join(format!("ncl-output-merge-{}", std::process::id()));
    let out = root.join("out");
    fs::create_dir_all(&out).unwrap_or_else(|error| panic!("{}: {error}", out.display()));
    let input = root.join("unit.lisp");
    fs::write(&input, "(defvar *output-merge* t)")
        .unwrap_or_else(|error| panic!("{}: {error}", input.display()));
    let input_text = format!("{:?}", input.to_string_lossy());
    let absolute_directory = format!("{:?}", format!("{}/", out.to_string_lossy()));
    let mut runtime = runtime();
    for (designator, expected) in [
        ("\"relative.fasl\"", root.join("relative.fasl")),
        ("\"out/nested\"", out.join("nested.fasl")),
        ("\"out/\"", out.join("unit.fasl")),
        (
            "#p\"relative-pathname.fasl\"",
            root.join("relative-pathname.fasl"),
        ),
        (absolute_directory.as_str(), out.join("unit.fasl")),
        ("\"\"", root.join("unit.fasl")),
    ] {
        let _ = fs::remove_file(&expected);
        assert_true(
            &mut runtime,
            &format!("(if (compile-file {input_text} :output-file {designator}) t nil)"),
        );
        assert!(expected.is_file(), "{designator}: {}", expected.display());
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn type_error_returns_why_its_condition_could_not_be_built() {
    let object = super::must(ncl_object::Runtime::new(), "object runtime");
    let mut ctx = ncl_object::ThreadContext::new();
    let unregistered = type_error(&mut ctx, &object, Word::fixnum(1), &[]);
    assert_ne!(unregistered, ObjectError::TypeError);

    super::must(ctx.register(&object), "register");
    // The condition classes are not registered in this runtime.
    let classless = type_error(&mut ctx, &object, Word::fixnum(1), &[]);
    assert_eq!(classless, ObjectError::Layout);
    assert!(ctx.take_pending_condition().is_none());
}

#[test]
fn nil_is_a_string_designator() {
    let mut runtime = runtime();
    assert_true(
        &mut runtime,
        "(progn (provide nil) (if (member \"NIL\" *modules* :test (function equal)) t nil))",
    );
}

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds each sweep, far above the allocations of one signal.
const ALLOCATION_LIMIT: usize = 8192;

/// Runs `signal` in a fresh runtime for each allocation failure, until it gets
/// far enough to answer `TypeError` with its condition pending.
fn sweep_signal(signal: impl Fn(&mut Runtime) -> ObjectError) {
    for count in 0..ALLOCATION_LIMIT {
        let mut runtime = runtime();
        fail_allocation_after(&mut runtime, count);
        let error = signal(&mut runtime);
        fail_allocation_after(&mut runtime, usize::MAX);
        if error == ObjectError::TypeError {
            assert!(count > 0, "the signal allocates nothing");
            return;
        }
        // Building the condition record reports exhaustion as a bad layout.
        assert!(
            error == EXHAUSTED || error == ObjectError::Layout,
            "at allocation {count}: {error:?}"
        );
    }
    panic!("the signal never succeeded");
}

fn fail_allocation_after(runtime: &mut Runtime, count: usize) {
    runtime
        .context
        .thread_access()
        .set_fail_allocation_after_for_test(count)
        .unwrap_or_else(|error| panic!("allocation injection: {error:?}"));
}

#[test]
fn a_type_error_reports_each_failed_allocation() {
    sweep_signal(|runtime| {
        type_error(
            &mut runtime.context,
            &runtime.object,
            Word::fixnum(5),
            &[
                TypeAtom::Symbol("NCL-SWEEP-TYPE"),
                TypeAtom::List(&[TypeAtom::Symbol("NCL-SWEEP-OPERATOR"), TypeAtom::Datum]),
                TypeAtom::Integer(1),
            ],
        )
    });
}

#[test]
fn a_file_error_reports_each_failed_allocation() {
    sweep_signal(|runtime| {
        let pathname = HeapRootedWord::new(&runtime.context, Word::fixnum(1))
            .unwrap_or_else(|error| panic!("root: {error}"));
        signal_file_error(&mut runtime.context, &runtime.object, &pathname)
    });
}
