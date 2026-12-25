//! `TYPEP` of a number range with a NaN object or a bound that is not a real number.

use ncl_object::{ObjectError, Runtime, ThreadContext, Word, make_double};
use ncl_types::{NumberKind, RealBound, TypeError, TypeSpecifier, Value, typep};

fn floats(low: RealBound, high: RealBound) -> TypeSpecifier {
    TypeSpecifier::NumberRange {
        kind: NumberKind::Float,
        low,
        high,
    }
}

#[test]
fn a_range_reports_its_bad_bounds_and_excludes_what_it_cannot_order() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let nan = make_double(&mut ctx, &runtime, f64::NAN)?.as_word();
    let zero = || RealBound::Exclusive(Value::Integer(0));
    let invalid = || RealBound::Inclusive(Value::Nil);

    for range in [
        floats(invalid(), RealBound::Unbounded),
        floats(RealBound::Unbounded, invalid()),
    ] {
        let result = typep(&mut ctx, &runtime, nan, &range);
        assert_eq!(result, Err(TypeError::InvalidForm), "{range:?}");
    }
    for (object, range, expected) in [
        (
            nan,
            floats(RealBound::Unbounded, RealBound::Unbounded),
            true,
        ),
        (nan, floats(zero(), RealBound::Unbounded), false),
        (nan, floats(RealBound::Unbounded, zero()), false),
        (Word::NIL, floats(zero(), RealBound::Unbounded), false),
    ] {
        let result = typep(&mut ctx, &runtime, object, &range);
        assert_eq!(result, Ok(expected), "{object:?} {range:?}");
    }
    Ok(())
}
