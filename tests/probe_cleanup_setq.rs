//! Probe: is a `setq` made by an `unwind-protect` cleanup visible to the handler
//! that the unwind reaches? Runs on a base without argument-count checks.

#![allow(missing_docs)]

#[path = "common/mod.rs"]
mod common;

use common::{CliEvalCase, assert_ncl_eval_cases};

#[test]
fn cleanup_setq_is_visible_after_error() {
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "setq-error",
        "(let ((n 0)) (handler-case (unwind-protect (error \"x\") (setq n 1)) (error () n)))",
        "1",
    )]);
}

#[test]
fn cleanup_setq_is_visible_after_program_error() {
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "setq-program-error",
        "(let ((n 0)) (handler-case (unwind-protect (error 'program-error) (setq n 1)) (program-error () n)))",
        "1",
    )]);
}

#[test]
fn cleanup_runs_when_its_effect_is_in_the_heap() {
    assert_ncl_eval_cases(&[CliEvalCase::new(
        "rplaca-error",
        "(let ((n (list 0))) (handler-case (unwind-protect (error \"x\") (rplaca n 1)) (error () (car n))))",
        "1",
    )]);
}
