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
fn every_cleanup_runs_with_room_for_a_large_frame() {
    let variables: Vec<String> = (0..600).map(|index| format!("v{index}")).collect();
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
