//! Recursion that outgrows the control stack signals `STORAGE-CONDITION`.

#[path = "common/mod.rs"]
mod common;

use std::process::{Command, Output};

fn eval(form: &str) -> Output {
    common::run_command(Command::new(env!("CARGO_BIN_EXE_ncl")).args(["--eval", form]))
}

fn assert_prints(form: &str, expected: &str) {
    let result = eval(form);
    assert!(result.status.success(), "{form}: {result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        expected,
        "{form}"
    );
}

fn caught(body: &str) -> String {
    format!("(handler-case {body} (storage-condition () :caught))")
}

const DEEP: &str = "(labels ((f (n) (1+ (f (1+ n))))) (f 0))";

#[test]
fn the_condition_can_be_caught_again_and_again() {
    let form = format!(
        "(let ((count 0)) (dotimes (i 100 count) (when (eq {} :caught) (incf count))))",
        caught(DEEP)
    );
    assert_prints(&form, "100");
}

#[test]
fn every_way_of_calling_reaches_the_check() {
    for body in [
        "(progn (defun g () (eval '(g))) (g))",
        "(labels ((f (x) (mapcar #'f (list x)))) (f 0))",
        "(labels ((f (n) (1+ (funcall #'f n)))) (f 0))",
        "(labels ((f (n) (1+ (apply #'f (list n))))) (f 0))",
        "(progn (defun g () (1+ (eval '(g)))) (g))",
        "(labels ((f (n) (1+ (f n)))) (handler-bind ((error (lambda (c) (f 0)))) (error \"x\")))",
        "(labels ((f (n) (1+ (f n)))) (unwind-protect 1 (f 0)))",
    ] {
        assert_prints(&caught(body), ":CAUGHT");
    }
}

#[test]
fn every_cleanup_runs_with_room_for_its_frame() {
    let variables: Vec<String> = (0..64).map(|index| format!("v{index}")).collect();
    let bindings: Vec<String> = variables.iter().map(|name| format!("({name} n)")).collect();
    let form = format!(
        "(let ((entered 0) (done 0)) \
           (labels ((big (n) (let ({}) (+ {}))) \
                    (f (n) (incf entered) (unwind-protect (1+ (f n)) (big 1) (incf done)))) \
             (list {} (plusp entered) (= entered done))))",
        bindings.join(" "),
        variables.join(" "),
        caught("(f 0)")
    );
    assert_prints(&form, "(:CAUGHT T T)");
}

#[test]
fn catch_inside_a_handler_or_cleanup_keeps_the_reserve_until_the_exit_ends() {
    let form = "(let ((results nil)) \
         (labels ((f (n) (1+ (f n))) \
                  (local () (catch 'x (throw 'x 1)))) \
           (dotimes (i 3 results) \
             (push (catch 'out \
                     (handler-bind ((storage-condition \
                                      (lambda (c) (local) (throw 'out :handled)))) \
                       (unwind-protect (f 0) (local)))) \
                   results))))";
    assert_prints(form, "(:HANDLED :HANDLED :HANDLED)");
}

#[test]
fn a_declining_handler_leaves_the_condition_to_the_next_one() {
    let body = format!("(handler-bind ((storage-condition (lambda (c) nil))) {DEEP})");
    let form = format!("(list {0} {0})", caught(&body));
    assert_prints(&form, "(:CAUGHT :CAUGHT)");
}

#[test]
fn an_unhandled_or_repeated_exhaustion_ends_at_the_top_level() {
    let in_handler = caught(
        "(labels ((f (n) (1+ (f n)))) \
           (handler-bind ((storage-condition (lambda (c) (f 0)))) (f 0)))",
    );
    let in_cleanup = caught("(labels ((f (n) (1+ (f n)))) (unwind-protect (f 0) (f 0)))");
    for form in [DEEP, &in_handler, &in_cleanup] {
        let result = eval(form);
        assert_eq!(result.status.code(), Some(1), "{form}: {result:?}");
        assert!(result.stdout.is_empty(), "{form}: {result:?}");
    }
}

/// A form that binds `x` to a structure nested `DEPTH` deep and runs `body`.
fn on_a_deep_value(wrap: &str, body: &str) -> String {
    format!("(let ((x 1)) (dotimes (i {DEPTH}) (setq x {wrap})) {body})")
}

const DEPTH: usize = 500_000;

#[test]
fn type_specifier_consumers_preserve_stack_exhaustion() {
    for body in [
        "(make-string 1 :element-type x)",
        "(macroexpand-1 (list 'loop 'with 'v 'of-type x))",
        "(ncl-ext::push-handler x #'identity)",
        "(ncl-ext::push-handler-group (list x) (list #'identity))",
        "(subtypep x t)",
        "(subtypep t x)",
    ] {
        let form = on_a_deep_value("(list x)", &format!("(progn {body} :returned)"));
        assert_prints(&caught(&form), ":CAUGHT");
    }
}

#[test]
fn coerce_preserves_exhaustion_in_deftype_expansion() {
    let form = "(progn (deftype deep () (labels ((f (n) (1+ (f n)))) (f 0))) \
                (handler-case (coerce 1 'deep) (storage-condition () :caught)))";
    assert_prints(form, ":CAUGHT");
}

#[test]
fn long_flat_type_specifiers_do_not_exhaust_the_stack() {
    assert_prints(
        "(typep 1 (cons 'or (make-list 200000 :initial-element 'integer)))",
        "T",
    );
    assert_prints(
        "(typep 1 (cons 'member (make-list 200000 :initial-element 2)))",
        "NIL",
    );
    assert_prints(
        "(let ((tail (list 'integer))) (setf (cdr tail) tail) \
                   (handler-case (typep 1 (cons 'or tail)) (type-error () :caught)))",
        ":CAUGHT",
    );
}

#[test]
fn walking_a_deep_value_signals_the_condition() {
    for body in [
        "(copy-tree x)",
        "(subst 2 1 x)",
        "(subst-if 2 #'numberp x)",
        "(nsubst 2 1 x)",
        "(sublis '((1 . 2)) x)",
        "(nsublis '((1 . 2)) x)",
        "(prin1-to-string x)",
        "(format nil \"~a\" x)",
        "(pprint x (make-broadcast-stream))",
        "(typep 1 x)",
        "(eval (list (car '`1) x))",
        "(coerce 1 x)",
        "(make-array 1 :element-type x)",
        "(make-sequence (list (quote vector) x) 1)",
        "(upgraded-array-element-type x)",
        "(upgraded-complex-part-type x)",
    ] {
        let form = on_a_deep_value("(list x)", &format!("(progn {body} :returned)"));
        assert_prints(&caught(&form), ":CAUGHT");
    }
    let vectors = on_a_deep_value("(vector x)", "(progn (prin1-to-string x) :returned)");
    assert_prints(&caught(&vectors), ":CAUGHT");
}

#[test]
fn evaluating_a_deeply_nested_form_signals_the_condition() {
    const EVAL_DEPTH: usize = 200_000;
    for wrap in ["(list 'progn x)", "(list '+ x 1)", "(list 'if x 1 2)"] {
        for body in ["(eval x)", "(compile nil (list 'lambda () x))"] {
            let form = format!(
                "(let ((x 1)) (dotimes (i {EVAL_DEPTH}) (setq x {wrap})) (progn {body} :returned))"
            );
            assert_prints(&caught(&form), ":CAUGHT");
        }
    }
    let expanding = "(progn (defmacro m () '(list (m))) (eval '(m)))";
    assert_prints(&caught(expanding), ":CAUGHT");
    // A top-level expansion turns any exit of a handler into PROGRAM-ERROR, so
    // this one only has to end without aborting.
    let result = eval(&caught("(progn (defmacro m () '(list (m))) (m))"));
    assert_eq!(result.status.code(), Some(1), "{result:?}");
}

#[test]
fn loading_deep_or_circular_source_signals_the_condition() -> std::io::Result<()> {
    let nested = format!("'{}{}", "(".repeat(DEPTH), ")".repeat(DEPTH));
    for (name, source) in [
        ("nested", nested.as_str()),
        ("circular-call", "#1=(f #1#)"),
        ("circular-progn", "#1=(progn #1#)"),
    ] {
        let path = std::env::temp_dir().join(format!(
            "ncl-control-stack-{}-{name}.lisp",
            std::process::id()
        ));
        std::fs::write(&path, source)?;
        let form = format!("(load \"{}\")", path.display());
        assert_prints(&caught(&form), ":CAUGHT");
        std::fs::remove_file(path)?;
    }
    Ok(())
}
