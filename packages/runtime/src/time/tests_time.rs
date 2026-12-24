use super::calendar::{DecodedTime, days_in_month, decode, encode, full_year};
use super::{MAX_FIXNUM, internal_time_ticks};
use crate::Runtime;

fn assert_true(source: &str) {
    let mut runtime = test_value(Runtime::new());
    let value = test_value(runtime.eval(source));
    assert_eq!(runtime.format_result(value), "T", "{source}");
}

fn test_value<T>(result: Result<T, crate::RuntimeError>) -> T {
    match result {
        Ok(value) => value,
        // check-added-lines: allow(panic) test-only setup failure
        Err(error) => panic!("runtime: {error}"),
    }
}

#[test]
fn internal_time_saturates_at_the_largest_positive_fixnum() {
    assert_eq!(internal_time_ticks(0), 0);
    assert_eq!(internal_time_ticks(999), 0);
    assert_eq!(internal_time_ticks(1_000), 1);
    assert_eq!(internal_time_ticks(2_001), 2);
    assert_eq!(
        internal_time_ticks((MAX_FIXNUM as u128 + 1) * 1_000),
        MAX_FIXNUM
    );
    assert_eq!(internal_time_ticks(u128::MAX), MAX_FIXNUM);
}

#[test]
fn monotonic_clock_values_do_not_decrease() {
    let first = super::current_internal_time().as_fixnum();
    let second = super::current_internal_time().as_fixnum();
    assert!(matches!(
        (first, second),
        (Some(first), Some(second)) if first >= 0 && second >= first
    ));
}

#[test]
fn calendar_round_trips_across_leap_rules() {
    let epoch = DecodedTime {
        second: 0,
        minute: 0,
        hour: 0,
        date: 1,
        month: 1,
        year: 1900,
        day_of_week: 0,
    };
    assert_eq!(decode(0, 0), epoch);
    assert_eq!(decode(0, 3600).year, 1899);
    assert_eq!(encode(0, 0, 0, 1, 1, 1970, 0), Some(2_208_988_800));
    for year in [1900, 1999, 2000, 2024, 2100, 2400] {
        for month in 1..=12 {
            for date in [1, days_in_month(year, month)] {
                let Some(time) = encode(59, 58, 23, date, month, year, -32_400) else {
                    // check-added-lines: allow(panic) test-only assertion
                    panic!("{year}-{month}-{date} does not encode");
                };
                let decoded = decode(time, -32_400);
                assert_eq!(
                    (decoded.year, decoded.month, decoded.date),
                    (year, month, date)
                );
                assert_eq!((decoded.hour, decoded.minute, decoded.second), (23, 58, 59));
            }
        }
    }
    assert_eq!(days_in_month(1900, 2), 28);
    assert_eq!(days_in_month(2000, 2), 29);
    assert_eq!(days_in_month(2024, 2), 29);
    assert_eq!(days_in_month(2025, 2), 28);
    assert_eq!(encode(0, 0, 0, 1, 1, i64::MAX, 0), None);
}

#[test]
fn two_digit_years_resolve_within_fifty_years() {
    assert_eq!(full_year(26, 2026), 2026);
    assert_eq!(full_year(76, 2026), 1976);
    assert_eq!(full_year(75, 2026), 2075);
    assert_eq!(full_year(2001, 2026), 2001);
}

#[test]
fn universal_time_builtins_use_the_given_zone() {
    assert_true("(= (encode-universal-time 0 0 9 1 1 1970 -9) 2208988800)");
    assert_true(
        "(equal (multiple-value-list (decode-universal-time 2208988800 -9)) \
                '(0 0 9 1 1 1970 3 nil -9))",
    );
    assert_true(
        "(equal (multiple-value-list (decode-universal-time 2208988800 11/2)) \
                '(0 30 18 31 12 1969 2 nil 11/2))",
    );
    assert_true("(> (get-universal-time) 3900000000)");
    assert_true("(null (sleep 0))");
    assert_true("(null (sleep 1/1000))");
    assert_true("(null (sleep 0.001d0))");
}

#[test]
fn time_builtins_reject_values_outside_their_domains() {
    for form in [
        "(sleep -1)",
        "(sleep -1/2)",
        "(sleep -1.0d0)",
        "(sleep (- (expt 2 80)))",
        "(sleep 'a)",
        "(decode-universal-time -1 0)",
        "(decode-universal-time 'a 0)",
        "(decode-universal-time 0 25)",
        "(decode-universal-time 0 1/7)",
        "(decode-universal-time 0 'a)",
        "(encode-universal-time 60 0 0 1 1 2000 0)",
        "(encode-universal-time 0 60 0 1 1 2000 0)",
        "(encode-universal-time 0 0 24 1 1 2000 0)",
        "(encode-universal-time 0 0 0 29 2 2001 0)",
        "(encode-universal-time 0 0 0 1 13 2000 0)",
        "(encode-universal-time 0 0 0 1 1 1899 0)",
    ] {
        assert_true(&format!(
            "(handler-case (progn {form} nil) \
               (type-error (c) (not (typep (type-error-datum c) (type-error-expected-type c)))))"
        ));
    }
    // The zones that are valid stay within the type reported for an invalid one.
    assert_true(
        "(handler-case (progn (decode-universal-time 0 1/7) nil) \
           (type-error (c) (typep 11/2 (type-error-expected-type c))))",
    );
}

#[test]
fn time_builtins_accept_every_rational_representation() {
    assert_true("(null (sleep (/ 1 (expt 2 80))))");
    // Both halves of these ratios are beyond the range of a double.
    assert_true("(null (sleep (/ (1+ (expt 10 400)) (expt 10 402))))");
    assert_true("(null (sleep (/ (expt 10 400) (1+ (expt 10 800)))))");
    assert_true("(= (encode-universal-time 0 0 0 2 1 1900 0) 86400)");
    assert_true(
        "(= (nth-value 5 (decode-universal-time most-positive-fixnum 0)) (nth-value 5 (decode-universal-time most-positive-fixnum 1/2)))",
    );
    for form in [
        "(sleep (/ (- (expt 2 80)) 3))",
        "(sleep (/ (- (1+ (expt 10 400))) (expt 10 402)))",
        "(sleep (/ -1 (expt 10 400)))",
        "(decode-universal-time 0 1.0d0)",
        "(decode-universal-time 0 (expt 2 80))",
        "(decode-universal-time 0 (/ 1 (expt 2 80)))",
        "(encode-universal-time 0 0 0 1 1 (expt 2 80) 0)",
        "(encode-universal-time 0 0 0 1 1 most-positive-fixnum 0)",
        "(encode-universal-time 0 0 0 1 1 1900 -1)",
        "(encode-universal-time 0 0 0 1 'a 2000 0)",
        "(encode-universal-time 0 0 0 1 1 2000 25)",
    ] {
        assert_true(&format!(
            "(handler-case (progn {form} nil) (type-error () t))"
        ));
    }
}

#[test]
fn an_omitted_time_zone_is_utc() {
    assert_true(
        "(equal (multiple-value-list (decode-universal-time 2208988800)) \
                '(0 0 0 1 1 1970 3 nil 0))",
    );
    assert_true("(= (encode-universal-time 0 0 0 1 1 1970) 2208988800)");
}

#[test]
fn get_decoded_time_decodes_the_current_time_in_utc() {
    assert_true(
        "(let* ((before (get-universal-time)) \
                (values (multiple-value-list (get-decoded-time))) \
                (after (get-universal-time))) \
           (and (= (length values) 9) \
                (equal (nthcdr 7 values) '(nil 0)) \
                (<= before \
                    (encode-universal-time (first values) (second values) (third values) \
                                           (fourth values) (fifth values) (sixth values)) \
                    after) \
                (= (seventh values) \
                   (nth-value 6 (decode-universal-time before)))))",
    );
}

#[test]
fn time_builtins_return_exactly_one_value() {
    for form in [
        "(get-internal-real-time)",
        "(get-internal-run-time)",
        "(get-universal-time)",
        "(sleep 0)",
    ] {
        assert_true(&format!(
            "(= 1 (length (multiple-value-list (progn (values 1 2 3) {form}))))"
        ));
    }
}
