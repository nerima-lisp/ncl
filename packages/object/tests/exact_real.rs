//! Exact ordering of reals that no machine number holds.

use std::cmp::Ordering;

use ncl_object::ExactReal;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn double(value: f64) -> Result<ExactReal, Box<dyn std::error::Error>> {
    Ok(ExactReal::from_f64(value).ok_or("not a number")?)
}

fn fraction(numerator: i64, denominator: i64) -> Result<ExactReal, Box<dyn std::error::Error>> {
    Ok(ExactReal::from_fraction(numerator, denominator).ok_or("zero denominator")?)
}

#[test]
fn reals_are_ordered_by_value() -> TestResult {
    let ascending = [
        double(f64::NEG_INFINITY)?,
        double(-1e300)?,
        fraction(-1, 3)?,
        double(-f64::MIN_POSITIVE)?,
        double(0.0)?,
        double(f64::from_bits(1))?,
        // The nearest double to one third is below it.
        double(1.0 / 3.0)?,
        fraction(1, 3)?,
        fraction(i64::MAX, 2)?,
        fraction(i64::MAX, 1)?,
        double(1e300)?,
        double(2e300)?,
        double(f64::INFINITY)?,
    ];
    for (left_index, left) in ascending.iter().enumerate() {
        for (right_index, right) in ascending.iter().enumerate() {
            assert_eq!(
                left.compare(right),
                left_index.cmp(&right_index),
                "{left:?} {right:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn equal_values_compare_equal_and_non_numbers_are_refused() -> TestResult {
    assert_eq!(double(-0.0)?.compare(&fraction(0, 5)?), Ordering::Equal);
    assert_eq!(double(0.5)?.compare(&fraction(-2, -4)?), Ordering::Equal);
    assert!(ExactReal::from_f64(f64::NAN).is_none());
    assert!(ExactReal::from_fraction(1, 0).is_none());
    Ok(())
}
