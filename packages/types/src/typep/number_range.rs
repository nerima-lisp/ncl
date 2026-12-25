//! `typep` for `(real low high)` and its rational and float subsets.

use std::cmp::Ordering;

use ncl_object::{
    ObjectRef, Ratio, ThreadContext, Word, classify_object, ratio_denominator, ratio_numerator,
};

use crate::interval::{Bound, Num, Openness};
use crate::typeset::real_bound;
use crate::{NumberKind, RealBound, TypeError};

pub(super) fn typep_number_range(
    ctx: &ThreadContext,
    object: Word,
    kind: NumberKind,
    low: &RealBound,
    high: &RealBound,
) -> Result<bool, TypeError> {
    let (Some(low), Some(high)) = (real_bound(low), real_bound(high)) else {
        return Err(TypeError::InvalidForm);
    };
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "Only real numbers can be in a real range."
    )]
    let within = match classify_object(ctx, object) {
        ObjectRef::Fixnum(value) if kind != NumberKind::Float => {
            let value = Num::Int(i128::from(value));
            satisfies(low, |end| value.compare(end), Ordering::Greater)
                && satisfies(high, |end| value.compare(end), Ordering::Less)
        }
        ObjectRef::Bignum(_) if kind != NumberKind::Float => {
            // Every finite bound of this kind fits well inside a double.
            let value = Num::Float(to_f64(ctx, object)?);
            satisfies(low, |end| value.compare(end), Ordering::Greater)
                && satisfies(high, |end| value.compare(end), Ordering::Less)
        }
        ObjectRef::Ratio(_) if kind != NumberKind::Float => {
            let ratio = Ratio::from_word(object);
            let exact = ratio_numerator(ctx, ratio)?
                .as_fixnum()
                .zip(ratio_denominator(ctx, ratio)?.as_fixnum())
                .and_then(|(numerator, denominator)| Num::ratio(numerator, denominator));
            // A part beyond a fixnum has no exact endpoint to stand for it.
            let value = match exact {
                Some(value) => value,
                None => Num::Float(to_f64(ctx, object)?),
            };
            satisfies(low, |end| value.compare(end), Ordering::Greater)
                && satisfies(high, |end| value.compare(end), Ordering::Less)
        }
        ObjectRef::DoubleFloat(_) if kind != NumberKind::Rational => {
            let value = Num::Float(to_f64(ctx, object)?);
            satisfies(low, |end| value.compare(end), Ordering::Greater)
                && satisfies(high, |end| value.compare(end), Ordering::Less)
        }
        _ => false, // check-added-lines: allow(wildcard) other kinds are outside the range
    };
    Ok(within)
}

fn satisfies(bound: Bound, compare: impl Fn(Num) -> Ordering, inside: Ordering) -> bool {
    bound.is_none_or(|(end, openness)| {
        let order = compare(end);
        order == inside || (order == Ordering::Equal && openness == Openness::Closed)
    })
}

/// Approximate a real number as a double.
fn to_f64(ctx: &ThreadContext, word: Word) -> Result<f64, TypeError> {
    crate::builtins::real_to_f64(ctx, word).map_err(TypeError::from)
}
