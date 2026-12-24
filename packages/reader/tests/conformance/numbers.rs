//! Integers, ratios, and complex numbers.

use ncl_reader::{ReadBase, ReadError};

use crate::support::Lisp;

#[test]
fn ratios_read_in_lowest_terms() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("1/2", "1/2"),
        ("+1/2", "1/2"),
        ("-6/4", "-3/2"),
        ("4/2", "2"),
        ("-4/2", "-2"),
        ("0/5", "0"),
        ("-0/5", "0"),
        ("7/7", "1"),
        ("3/9", "1/3"),
        ("012/008", "3/2"),
        ("270/192", "45/32"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn ratios_of_bignums_read_in_lowest_terms() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        // 2^64 / 2^32
        ("#x10000000000000000/100000000", "4294967296"),
        // 3 * 2^64 / 2^65
        ("#x30000000000000000/20000000000000000", "3/2"),
        // (2^96 - 1) / (2^48 - 1) = 2^48 + 1
        ("#xffffffffffffffffffffffff/ffffffffffff", "281474976710657"),
        // 10^40 / 10^39
        (
            "10000000000000000000000000000000000000000/1000000000000000000000000000000000000000",
            "10",
        ),
        ("1/18446744073709551616", "1/+[0, 0, 1]"),
        ("-18446744073709551616/3", "-[0, 0, 1]/3"),
        (
            "#x10000000000000001/10000000000000003",
            "+[1, 0, 1]/+[3, 0, 1]",
        ),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn fixnum_limits_separate_fixnums_from_bignums() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("4611686018427387903", "4611686018427387903"),
        ("4611686018427387904", "+[0, 40000000]"),
        ("-4611686018427387904", "-4611686018427387904"),
        ("-4611686018427387905", "-[1, 40000000]"),
        ("00000000000000000000000000012", "12"),
        ("-0", "0"),
        ("18446744073709551616.", "+[0, 0, 1]"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn a_zero_denominator_is_an_error() {
    let mut lisp = Lisp::new();
    for text in ["1/0", "0/0", "-3/00", "#b1/0", "#36r1/0"] {
        assert!(
            matches!(lisp.read(text), Err(ReadError::InvalidNumber(_))),
            "{text}"
        );
    }
}

#[test]
fn a_slash_without_digits_on_both_sides_makes_a_symbol() {
    let mut lisp = Lisp::new();
    for text in ["1/-2", "1/+2", "1/", "/2", "1/2/3", "1/2.", "1/A"] {
        assert_eq!(lisp.shown(text), Ok(text.to_owned()), "{text}");
    }
}

#[test]
fn ratios_use_the_read_base() {
    let mut lisp = Lisp::new();
    let base = ReadBase::new(16).unwrap();
    let ratio = lisp
        .read_with("a/14", |options| options.set_read_base(base))
        .unwrap();
    assert_eq!(lisp.show(ratio.get()), "1/2");
}

#[test]
fn radix_macros_read_rationals_in_their_base() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("#b101", "5"),
        ("#B-101", "-5"),
        ("#b10/100", "1/2"),
        ("#o17", "15"),
        ("#O-10/11", "-8/9"),
        ("#xFf", "255"),
        ("#x-a/f", "-2/3"),
        ("#d10", "10"),
        ("#D3/6", "1/2"),
        ("#3r12", "5"),
        ("#36Rzz", "1295"),
        ("#3r-10/20", "-1/2"),
        ("#x+0", "0"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn radix_macros_reject_what_is_not_a_rational() {
    let mut lisp = Lisp::new();
    for text in [
        "#b", "#b2", "#b1/2", "#o8", "#xg", "#x1.5", "#d1.5", "#d1e3", "#x\\1", "#x|1|", "#x||1",
        "#x1||\\2", "#b ", "#b(1)", "#x1/", "#d-",
    ] {
        assert!(
            matches!(lisp.read(text), Err(ReadError::InvalidNumber(_))),
            "{text}"
        );
    }
    for (text, base) in [("#0r0", 0), ("#1r0", 1), ("#37r0", 37)] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::InvalidBase(base)),
            "{text}"
        );
    }
}

#[test]
fn complex_literals_read_their_parts_as_a_list() {
    let mut lisp = Lisp::new();
    for (text, shown) in [
        ("#c(1 2)", "#C(1 2)"),
        ("#C(-1/2 4/6)", "#C(-1/2 2/3)"),
        ("#c (1 2)", "#C(1 2)"),
        ("#c( 1 #|note|# 2 )", "#C(1 2)"),
        ("#c(3 0)", "3"),
        ("#c(1/2 0)", "1/2"),
        ("#c(18446744073709551616 0)", "+[0, 0, 1]"),
        ("#c(0 1)", "#C(0 1)"),
    ] {
        assert_eq!(lisp.shown(text), Ok(shown.to_owned()), "{text}");
    }
}

#[test]
fn complex_literals_need_a_list() {
    let mut lisp = Lisp::new();
    for text in ["#c1", "#c x", "#c()", "#c\"ab\""] {
        assert!(
            matches!(lisp.read(text), Err(ReadError::InvalidNumber(_))),
            "{text}"
        );
    }
    for text in ["#c", "#c  ", "#c(1 2"] {
        assert_eq!(
            lisp.read(text).err(),
            Some(ReadError::UnexpectedEof),
            "{text}"
        );
    }
}
