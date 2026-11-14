//! End-to-end tests for the NCL command-line interface.

#[path = "common/mod.rs"]
mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

#[path = "cli/setf.rs"]
mod setf;

fn ncl() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ncl"))
}

fn path_str(path: &Path) -> &str {
    path.to_str()
        .unwrap_or_else(|| panic!("non-UTF-8 temp path"))
}

fn output(command: &mut Command) -> Output {
    common::run_command(command)
}

#[test]
fn eval_load_script_and_repl_use_runtime() {
    let eval = output(ncl().args(["--eval", "42"]));
    assert!(eval.status.success());
    assert_eq!(String::from_utf8_lossy(&eval.stdout).trim(), "42");

    let path = std::env::temp_dir().join(format!("ncl-cli-{}.lisp", std::process::id()));
    if let Err(error) = fs::write(&path, "43") {
        panic!("source file creation failed: {error}");
    }

    let load = output(ncl().args(["--load", path_str(&path)]));
    assert!(load.status.success());
    assert_eq!(String::from_utf8_lossy(&load.stdout).trim(), "43");

    let compile_file = output(ncl().args(["--compile-file", path_str(&path)]));
    assert!(compile_file.status.success());
    assert_eq!(String::from_utf8_lossy(&compile_file.stdout).trim(), "43");
    let fasl = path.with_extension("fasl");
    assert!(fasl.is_file());
    let load_fasl = output(ncl().args(["--load", path_str(&fasl)]));
    assert!(load_fasl.status.success());
    assert_eq!(String::from_utf8_lossy(&load_fasl.stdout).trim(), "43");

    let script = output(ncl().args(["--script", path_str(&path)]));
    assert!(script.status.success());
    assert!(script.stdout.is_empty());

    let mut repl = ncl();
    repl.stdin(Stdio::piped()).stdout(Stdio::piped());
    let repl_output = common::run_command_with_stdin(&mut repl, b"44\n");
    assert!(repl_output.status.success());
    assert!(String::from_utf8_lossy(&repl_output.stdout).contains("44"));

    let extra = output(ncl().args(["--eval", "42", "unexpected"]));
    assert_eq!(extra.status.code(), Some(2));

    if let Err(error) = fs::remove_file(path) {
        panic!("source file cleanup failed: {error}");
    }
    if let Err(error) = fs::remove_file(fasl) {
        panic!("FASL file cleanup failed: {error}");
    }
}

#[test]
fn common_lisp_load_is_a_callable_builtin() {
    let path = std::env::temp_dir().join(format!("ncl-load-builtin-{}.lisp", std::process::id()));
    if let Err(error) = fs::write(&path, "41") {
        panic!("source file creation failed: {error}");
    }
    let path = path_str(&path);

    let top_level = output(ncl().args(["--eval", &format!("(load \"{path}\")")]));
    assert!(top_level.status.success(), "{top_level:?}");
    assert_eq!(String::from_utf8_lossy(&top_level.stdout).trim(), "T");

    let funcall = output(ncl().args(["--eval", &format!("(funcall #'load \"{path}\")")]));
    assert!(funcall.status.success(), "{funcall:?}");
    assert_eq!(String::from_utf8_lossy(&funcall.stdout).trim(), "T");

    let builtin_funcall = output(ncl().args(["--eval", "(funcall #'car '(1))"]));
    assert!(builtin_funcall.status.success(), "{builtin_funcall:?}");
    assert_eq!(String::from_utf8_lossy(&builtin_funcall.stdout).trim(), "1");

    let local = output(ncl().args([
        "--eval",
        &format!("(progn (defun read-file (p) (load p)) (read-file \"{path}\"))"),
    ]));
    assert!(local.status.success(), "{local:?}");
    assert_eq!(String::from_utf8_lossy(&local.stdout).trim(), "T");

    let missing = output(ncl().args([
        "--eval",
        "(load \"ncl-file-that-does-not-exist\" :if-does-not-exist nil)",
    ]));
    assert!(missing.status.success(), "{missing:?}");
    assert_eq!(String::from_utf8_lossy(&missing.stdout).trim(), "NIL");
}

#[test]
fn load_parent_local_function_reference_with_nested_ncl_gc_does_not_crash() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clbench_gc_load.lisp");
    let result = output(ncl().args(["--load", path_str(&fixture)]));

    assert!(result.status.success(), "{result:?}");
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
}

#[test]
fn evals_internal_time_constant_and_functions() {
    let units = output(ncl().args(["--eval", "internal-time-units-per-second"]));
    assert!(units.status.success(), "{units:?}");
    assert_eq!(String::from_utf8_lossy(&units.stdout).trim(), "1000000");

    for source in ["(get-internal-real-time)", "(get-internal-run-time)"] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        let ticks = match String::from_utf8_lossy(&result.stdout)
            .trim()
            .parse::<i64>()
        {
            Ok(ticks) => ticks,
            Err(error) => panic!("{source} did not return an integer: {error}: {result:?}"),
        };
        assert!(ticks >= 0, "{source} returned negative time {ticks}");
    }
}

#[test]
fn repl_continues_forms_and_errors() {
    let mut repl = ncl();
    repl.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = common::run_command_with_stdin(&mut repl, b"(\n42)\n)\n7\n");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains('7'));
    assert!(String::from_utf8_lossy(&output.stderr).contains("ncl:"));
}

#[test]
fn cli_rejects_extra_arguments_for_file_modes() {
    let path = std::env::temp_dir().join(format!("ncl-cli-extra-{}.lisp", std::process::id()));
    if let Err(error) = fs::write(&path, "1") {
        panic!("source file creation failed: {error}");
    }

    for mode in ["--load", "--script", "--compile-file"] {
        let result = output(ncl().args([mode, path_str(&path), "unexpected"]));
        assert_eq!(result.status.code(), Some(2), "mode {mode}");
    }

    if let Err(error) = fs::remove_file(path) {
        panic!("source file cleanup failed: {error}");
    }
}

#[test]
fn evals_core_forms_through_native_builtin_entries() {
    for (source, expected) in [
        ("(+ 1 2)", "3"),
        ("(* 6 7)", "42"),
        ("(car (cons 1 2))", "1"),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
}

#[test]
fn evals_readable_objects() {
    for (source, expected) in [
        ("'(1 2 . 3)", "(1 2 . 3)"),
        ("#(1 \"two\" #\\x)", "#(1 \"two\" #\\x)"),
        (
            "'((\"hello\" #\\Space) #(1 \"nested\"))",
            "((\"hello\" #\\Space) #(1 \"nested\"))",
        ),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
}

#[test]
fn evals_native_functions_constants_and_closures() {
    for (source, expected) in [
        ("(progn (defun f (x) (+ x 1)) (f 41))", "42"),
        ("(funcall (let ((y 5)) (lambda (x) (+ x y))) 10)", "15"),
        (
            "(progn (defun fib (n) (if (< n 2) n (+ (fib (- n 1)) (fib (- n 2))))) (fib 25))",
            "75025",
        ),
        ("(if t 1 2)", "1"),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
}
#[test]
fn top_level_forms_run_in_order_for_definitions_and_macros() {
    for (source, expected) in [
        ("(progn (defmacro m (x) (list 'list x x)) (m 3))", "(3 3)"),
        (
            "(progn (defmacro quote-one (x) (list 'quote x)) (quote-one 7))",
            "7",
        ),
        ("(progn (defun f () 1) (f))", "1"),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }

    let result = output(ncl().args([
        "--eval",
        "(progn (defmacro m (x) (list 'list x x)) (funcall 'm 3))",
    ]));
    assert!(!result.status.success());

    let path = std::env::temp_dir().join(format!("ncl-macro-order-{}.lisp", std::process::id()));
    if let Err(error) = fs::write(&path, "(defmacro m (x) (list 'list x x))\n(m 3)\n") {
        panic!("source file creation failed: {error}");
    }
    let load = output(ncl().args(["--load", path_str(&path)]));
    assert!(load.status.success(), "{load:?}");
    assert_eq!(String::from_utf8_lossy(&load.stdout).trim(), "(3 3)");
    if let Err(error) = fs::remove_file(path) {
        panic!("source file cleanup failed: {error}");
    }
}

/// Every builtin below has no ISA-specific fast path, so a compiled call site
/// resolves its `ENTRY` to the generic native trampoline
/// (`ncl_runtime::builtin_trampoline`). Before that trampoline existed, each
/// of these silently crashed the process instead of running.
#[test]
fn evals_builtins_through_the_generic_native_trampoline() {
    for (source, expected) in [
        ("(list 1 2 3)", "(1 2 3)"),
        ("(length (list 1 2))", "2"),
        ("(null nil)", "T"),
        ("(null (quote a))", "NIL"),
        ("(1+ 2)", "3"),
        ("(progn (defvar *x* 5) *x*)", "5"),
        ("(reverse (quote (1 2 3)))", "(3 2 1)"),
        ("(string-upcase \"abc\")", "\"ABC\""),
        ("(gethash (quote a) (make-hash-table))", "NIL"),
        ("(mapcar #'1+ (quote (1 2 3)))", "(2 3 4)"),
        ("(values 1 2)", "1"),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }

    let path = std::env::temp_dir().join(format!("ncl-trampoline-{}.lisp", std::process::id()));
    if let Err(error) = fs::write(&path, "(length (reverse (mapcar #'1+ (list 1 2 3))))") {
        panic!("source file creation failed: {error}");
    }
    let load = output(ncl().args(["--load", path_str(&path)]));
    assert!(load.status.success(), "{load:?}");
    assert_eq!(String::from_utf8_lossy(&load.stdout).trim(), "3");
    if let Err(error) = fs::remove_file(&path) {
        panic!("source file cleanup failed: {error}");
    }
}

/// A builtin call with the wrong argument count must raise a clean error
/// through the generic trampoline, not crash the process.
#[test]
fn generic_builtin_trampoline_reports_wrong_argument_counts_cleanly() {
    for source in ["(car 1 2)", "(1+)", "(length)"] {
        let result = output(ncl().args(["--eval", source]));
        assert!(!result.status.success(), "{source}: {result:?}");
        assert!(
            result.status.code() == Some(1),
            "{source}: expected a clean exit(1), got {result:?}"
        );
        assert!(
            !String::from_utf8_lossy(&result.stderr).is_empty(),
            "{source}: expected an error message on stderr"
        );
    }
}
/// `catch`/`throw`, `unwind-protect`, `return-from` crossing a closure
/// boundary, and `progv`, backed by the return-code propagation engine in
/// `ncl-object`'s `nonlocal` module and `ncl-codegen`'s
/// `lower_return_or_throw`/`lower_pending_check`.
#[test]
fn evals_native_non_local_exits() {
    for (source, expected) in [
        ("(catch 'k (throw 'k 5))", "5"),
        ("(catch 'k (catch 'j (throw 'k 5)))", "5"),
        ("(unwind-protect 1 (setq *cli-nlx-a* 2))", "1"),
        ("(block b (funcall (lambda () (return-from b 42))))", "42"),
        (
            "(progn (block b (unwind-protect (return-from b 1) (setq *cli-nlx-b* 2))) *cli-nlx-b*)",
            "2",
        ),
        (
            "(progn (catch 'k (unwind-protect (throw 'k 1) (setq *cli-nlx-c* 9))) *cli-nlx-c*)",
            "9",
        ),
        ("(catch 'k (unwind-protect (throw 'k 1) 2))", "1"),
        ("(progv '(*cli-nlx-d*) '(3) *cli-nlx-d*)", "3"),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
}

/// `throw` to a tag with no enclosing `catch` reports a control error
/// instead of crashing or silently continuing; verified here with an
/// established-but-mismatched tag. See `nonlocal::tests::*` (ncl-object) for
/// the fully bare case, which still hits a pre-existing `ncl-opt` gap
/// documented in the design README.
#[test]
fn throw_to_a_mismatched_tag_reports_a_control_error() {
    let result = output(ncl().args(["--eval", "(catch 'k (throw 'j 1))"]));
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("ControlError"),
        "{result:?}"
    );
}

#[test]
fn mismatched_inner_catch_does_not_leave_a_stale_outer_frame() {
    let result = output(ncl().args([
        "--eval",
        "(catch 'final (progn (catch 'outer (catch 'inner (throw 'outer 5))) (throw 'outer 7)))",
    ]));
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("ControlError"),
        "{result:?}"
    );
}

#[test]
fn evals_variadic_calls_and_multiple_values() {
    for (source, expected) in [
        ("(list 1 2 3 4 5 6 7 8)", "(1 2 3 4 5 6 7 8)"),
        (
            "(progn (defun fun6 (a b c d e z) (list a b c d e z)) (fun6 1 2 3 4 5 6))",
            "(1 2 3 4 5 6)",
        ),
        (
            "(funcall (lambda (&rest r) r) 1 2 3 4 5 6)",
            "(1 2 3 4 5 6)",
        ),
        ("(apply #'+ 1 2 3 4 5 '(6 7))", "28"),
        ("(multiple-value-list (floor 7 2))", "(3 1)"),
        ("(nth-value 5 (floor 7 2))", "NIL"),
        ("(nth-value 1 (floor 7 2))", "1"),
        ("(multiple-value-bind (q r) (floor 7 2) (+ q r))", "4"),
        (
            "(progn (defun two () (values 1 2)) (multiple-value-list (two)))",
            "(1 2)",
        ),
        (
            "(multiple-value-call #'list (values 1 2) (values 3 4))",
            "(1 2 3 4)",
        ),
        (
            "(progn (defun two () (values 1 2)) (multiple-value-call #'list (two) (two)))",
            "(1 2 1 2)",
        ),
        ("(catch 'a (throw 'a 1) 2)", "1"),
    ] {
        let result = output(ncl().args(["--eval", source]));
        assert!(result.status.success(), "{source}: {result:?}");
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
}

#[test]
fn ansi_harness_fixture_loads_and_reaches_begin() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ansi_harness");
    let source = r#"
        (progn
          (load "gclload1.lsp")
          (load "gclload2.lsp")
          (format t "BEGIN ansi-harness-smoke~%")
          (unless (and (get 'randomized 'ncl::%clos-method-combination-definition)
                       (positive-integer-qualifier-p '(1))
                       (not (positive-integer-qualifier-p '(0))))
            (error "ANSI harness fixture definitions were not registered"))
          (format t "PASS ansi-harness-smoke~%")
          t)
    "#;
    let result = output(ncl().current_dir(fixture_dir).args(["--eval", source]));
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("BEGIN ansi-harness-smoke"), "{stdout}");
    assert!(stdout.contains("PASS ansi-harness-smoke"), "{stdout}");
}

// CLHS 7.6.6.3: a predicate selects which applicable methods enter its method group.
#[test]
fn randomized_method_combination_invokes_a_method_with_a_positive_integer_qualifier() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ansi_harness");
    let source = r#"
        (progn
          (load "gclload1.lsp")
          (load "gclload2.lsp")
          (load "random-aux.lsp")
          (let ((result (ansi-randomized-method :fixture)))
            (unless (or (eq result :low) (eq result :high))
              (error "RANDOMIZED selected no qualified method"))
            (format t "RANDOMIZED-RESULT ~S~%" result)
            result))
    "#;
    let result = output(ncl().current_dir(fixture_dir).args(["--eval", source]));
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        stdout.contains("RANDOMIZED-RESULT :LOW") || stdout.contains("RANDOMIZED-RESULT :HIGH"),
        "{stdout}"
    );
}

#[test]
fn long_form_method_combination_uses_groups_and_explicit_next_methods() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ansi_harness");
    let source = r#"
        (progn
          (load "random-aux.lsp")
          (defun ncl-ansiload-nonnegative-weight-p (qualifiers)
            (typep qualifiers '(cons (integer 0) null)))
          (define-method-combination ncl-ansiload-weighted ()
            ((primary-methods ())
             (method-list ncl-ansiload-nonnegative-weight-p)
             (ignored-methods *))
            (assert (= (length primary-methods) 1))
            (assert (= (length method-list) 2))
            (let* ((first-method (first method-list))
                   (second-method (second method-list))
                   (next-methods (cdr method-list))
                   (first-weight (first (method-qualifiers first-method)))
                   (second-weight (first (method-qualifiers second-method))))
              `(loop
                 (catch 'done
                   (return
                     (rcase
                       (,first-weight (call-method ,first-method ,next-methods))
                       (,second-weight (call-method ,second-method)))))))
          )
          (defgeneric ncl-ansiload-weighted-dispatch (value)
            (:method-combination ncl-ansiload-weighted))
          (defmethod ncl-ansiload-weighted-dispatch ((value integer)) :primary)
          (defmethod ncl-ansiload-weighted-dispatch 1 ((value integer))
            (list :integer (call-next-method)))
          (defmethod ncl-ansiload-weighted-dispatch 0 ((value t)) :zero-weight)
          (defmethod ncl-ansiload-weighted-dispatch :ignored ((value integer)) :ignored)
          (defmethod ncl-ansiload-weighted-dispatch 1 ((value string)) :string)
          (unless (equal (ncl-ansiload-weighted-dispatch 5) '(:integer :zero-weight))
            (error "Explicit CALL-METHOD next list returned an unexpected result"))
          (defgeneric ncl-ansiload-weighted-final-dispatch (value)
            (:method-combination ncl-ansiload-weighted))
          (defmethod ncl-ansiload-weighted-final-dispatch ((value integer)) :primary)
          (defmethod ncl-ansiload-weighted-final-dispatch 0 ((value integer)) :zero-weight)
          (defmethod ncl-ansiload-weighted-final-dispatch 1 ((value t)) :one-weight)
          (unless (eq (ncl-ansiload-weighted-final-dispatch 5) :one-weight)
            (error "Final RCASE clause returned an unexpected result"))
          (format t "DMC-GROUPS-RESULT (:INTEGER :ZERO-WEIGHT) :ONE-WEIGHT~%")
          t)
    "#;
    let result = output(ncl().current_dir(fixture_dir).args(["--eval", source]));
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        stdout.contains("DMC-GROUPS-RESULT (:INTEGER :ZERO-WEIGHT) :ONE-WEIGHT"),
        "{stdout}"
    );
}
