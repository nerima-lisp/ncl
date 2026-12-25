//! `typep` for `(real low high)` and its rational and float subsets.

use std::cmp::Ordering;

use ncl_object::{ExactReal, ObjectRef, ThreadContext, Word, classify_object};

use crate::{NumberKind, RealBound, TypeError, Value};

/// An endpoint and whether the range includes it.
type End = Option<(ExactReal, bool)>;

pub(super) fn typep_number_range(
    ctx: &ThreadContext,
    object: Word,
    kind: NumberKind,
    low: &RealBound,
    high: &RealBound,
) -> Result<bool, TypeError> {
    let low = end(ctx, low)?;
    let high = end(ctx, high)?;
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "Only real numbers can be in a real range."
    )]
    let of_kind = match classify_object(ctx, object) {
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) | ObjectRef::Ratio(_) => {
            kind != NumberKind::Float
        }
        ObjectRef::DoubleFloat(_) => kind != NumberKind::Rational,
        _ => false, // check-added-lines: allow(wildcard) other kinds are outside the range
    };
    if !of_kind {
        return Ok(false);
    }
    // A NaN has no place in the order, so only an unbounded range holds it.
    let Some(value) = ExactReal::from_word(ctx, object)? else {
        return Ok(low.is_none() && high.is_none());
    };
    Ok(satisfies(&low, &value, Ordering::Greater) && satisfies(&high, &value, Ordering::Less))
}

fn end(ctx: &ThreadContext, bound: &RealBound) -> Result<End, TypeError> {
    let (value, inclusive) = match bound {
        RealBound::Unbounded => return Ok(None),
        RealBound::Inclusive(value) => (value, true),
        RealBound::Exclusive(value) => (value, false),
    };
    let exact = match value {
        Value::Integer(integer) => ExactReal::from_fraction(*integer, 1),
        Value::Float(bits) => ExactReal::from_f64(f64::from_bits(*bits)),
        Value::Ratio {
            numerator,
            denominator,
        } => ExactReal::from_fraction(*numerator, *denominator),
        // A bignum, or a ratio with a bignum part.
        Value::Object { root, .. } => ExactReal::from_word(ctx, root.get())?,
        Value::Nil
        | Value::True
        | Value::Character(_)
        | Value::String(_)
        | Value::Symbol(_)
        | Value::Keyword(_)
        | Value::Opaque(_) => None,
    };
    exact
        .map(|exact| Some((exact, inclusive)))
        .ok_or(TypeError::InvalidForm)
}

fn satisfies(end: &End, value: &ExactReal, inside: Ordering) -> bool {
    end.as_ref().is_none_or(|(end, inclusive)| {
        let order = value.compare(end);
        order == inside || (order == Ordering::Equal && *inclusive)
    })
}
