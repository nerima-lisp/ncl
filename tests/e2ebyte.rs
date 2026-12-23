//! End-to-end tests for byte specifiers, byte fields and integer `RANDOM`.

#[path = "common/mod.rs"]
mod common;

use common::{CliEvalCase, assert_ncl_eval_cases};

fn assert_true(sources: &[&str]) {
    let cases = sources
        .iter()
        .map(|source| CliEvalCase::new(*source, *source, "T"))
        .collect::<Vec<_>>();
    assert_ncl_eval_cases(&cases);
}

#[test]
fn byte_specifiers_report_their_size_and_position() {
    assert_true(&[
        "(= (byte-size (byte 24 20)) 24)",
        "(= (byte-position (byte 24 20)) 20)",
        "(= (byte-size (byte 0 0)) 0)",
        "(= (byte-position (byte 0 0)) 0)",
        "(= (byte-size (byte 4294967295 0)) 4294967295)",
        "(= (byte-position (byte 0 1073741823)) 1073741823)",
    ]);
}

#[test]
fn byte_fields_are_read_from_integers_of_any_width() {
    assert_true(&[
        "(= (ldb (byte 8 0) 511) 255)",
        "(= (ldb (byte 0 0) -1) 0)",
        "(= (ldb (byte 8 0) -1) 255)",
        "(= (ldb (byte 62 0) -1) most-positive-fixnum)",
        "(= (ldb (byte 63 0) -1) (1- (ash 1 63)))",
        "(= (ldb (byte 127 0) -1) (1- (ash 1 127)))",
        "(= (ldb (byte 200 0) -1) (1- (ash 1 200)))",
        "(= (ldb (byte 4 200) (ash 5 200)) 5)",
        "(= (ldb (byte 8 200) -1) 255)",
        "(= (ldb (byte 8 196) (- (ash 1 200))) 240)",
        "(= (ldb (byte 8 1000000) 5) 0)",
        "(= (ldb (byte 1000000000 0) 5) 5)",
        "(eq (ldb-test (byte 0 0) -1) nil)",
        "(eq (ldb-test (byte 1 200) (ash 1 200)) t)",
        "(eq (ldb-test (byte 8 8) 255) nil)",
        "(= (mask-field (byte 8 4) -1) 4080)",
        "(= (mask-field (byte 0 4) -1) 0)",
        "(= (mask-field (byte 4 200) -1) (ash 15 200))",
    ]);
}

#[test]
fn byte_fields_are_replaced_in_integers_of_any_width() {
    assert_true(&[
        "(= (dpb 0 (byte 8 0) -1) -256)",
        "(= (dpb -1 (byte 0 10) 77) 77)",
        "(= (dpb 5 (byte 4 200) 0) (ash 5 200))",
        "(= (dpb 0 (byte 1 200) (- (ash 1 200))) (- (ash 1 201)))",
        "(= (dpb -1 (byte 63 0) 0) (1- (ash 1 63)))",
        "(= (deposit-field -1 (byte 8 4) 0) 4080)",
        "(= (deposit-field 0 (byte 0 4) -7) -7)",
        "(= (deposit-field (ash 5 200) (byte 4 200) 1) (+ (ash 5 200) 1))",
        "(= (deposit-field 0 (byte 4 200) -1) (- -1 (ash 15 200)))",
    ]);
}

#[test]
fn byte_functions_reject_values_that_are_not_byte_specifiers_or_integers() {
    assert_true(&[
        "(handler-case (byte-size 1.0) (type-error () t))",
        "(handler-case (byte-position -1) (type-error () t))",
        "(handler-case (byte -1 0) (type-error () t))",
        "(handler-case (ldb (byte 8 0) 1.0) (type-error () t))",
        "(handler-case (dpb 1.0 (byte 8 0) 0) (type-error () t))",
    ]);
}

#[test]
fn random_draws_stay_below_integer_limits_of_any_width() {
    let limits = [
        "1",
        "most-positive-fixnum",
        "(1+ most-positive-fixnum)",
        "(ash 1 127)",
        "(ash 1 128)",
        "(1+ (ash 1 200))",
        "(ash 1 1000)",
    ];
    let sources = limits.map(|limit| {
        format!(
            "(let ((n {limit}) (ok t)) \
               (dotimes (i 20 ok) \
                 (let ((v (random n))) \
                   (unless (and (integerp v) (<= 0 v) (< v n)) (setq ok nil)))))"
        )
    });
    assert_true(&sources.each_ref().map(String::as_str));
}

#[test]
fn random_draws_use_the_high_bits_of_wide_limits() {
    assert_true(&["(let ((seen nil)) \
           (dotimes (i 100 seen) \
             (when (>= (random (ash 1 200)) (ash 1 199)) (setq seen t))))"]);
}

#[test]
fn random_rejects_limits_that_are_not_positive() {
    assert_true(&[
        "(handler-case (random 0) (error () t))",
        "(handler-case (random -5) (error () t))",
        "(handler-case (random (- (ash 1 129))) (error () t))",
    ]);
}
