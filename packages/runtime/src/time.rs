use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ncl_object::{
    Arity, Bignum, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier,
    BuiltinImplementation, BuiltinName, BuiltinPackage, DoubleFloat, LambdaList, MultipleValues,
    ObjectError, ObjectRef, Package, Parameter, ParameterType, Ratio, Runtime, ThreadContext, Word,
    bignum_limbs, bignum_sign, classify_object, double_value, ratio_denominator, ratio_numerator,
    set_symbol_constant, set_symbol_value,
};

use crate::file_environment::signal::{TypeAtom, type_error};

mod calendar;
#[cfg(test)]
#[path = "time/tests_time.rs"]
mod tests;

const INTERNAL_TIME_UNITS_PER_SECOND: i64 = 1_000_000;
const NANOS_PER_INTERNAL_TIME_UNIT: u128 = 1_000;
const MAX_FIXNUM: i64 = i64::MAX >> ncl_sys::FIXNUM_TAG_BITS;
const NO_PARAMETERS: &[Parameter] = &[];

static MONOTONIC_BASE: OnceLock<Instant> = OnceLock::new();

fn internal_time_ticks(elapsed_nanos: u128) -> i64 {
    let elapsed_units = elapsed_nanos / NANOS_PER_INTERNAL_TIME_UNIT;
    i64::try_from(elapsed_units).map_or(MAX_FIXNUM, |ticks| ticks.min(MAX_FIXNUM))
}

fn current_internal_time() -> Word {
    let elapsed_nanos = MONOTONIC_BASE
        .get_or_init(Instant::now)
        .elapsed()
        .as_nanos();
    Word::fixnum(internal_time_ticks(elapsed_nanos))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin callbacks require the Result<Word, ObjectError> signature."
)]
fn get_internal_time(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(current_internal_time())
}

/// Seconds since 1900-01-01 00:00 GMT; a host clock set before 1970 reads as 1970.
fn current_universal_time() -> i64 {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    i64::try_from(unix).map_or(MAX_FIXNUM, |unix| {
        unix.saturating_add(calendar::UNIX_EPOCH_UNIVERSAL_TIME)
            .min(MAX_FIXNUM)
    })
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin callbacks require the Result<Word, ObjectError> signature."
)]
fn get_universal_time(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(Word::fixnum(current_universal_time()))
}

/// `value` rounded to the nearest `f64`; both halves convert exactly.
fn fixnum_to_f64(value: i64) -> Result<f64, ObjectError> {
    let high = i32::try_from(value >> 32).map_err(|_| ObjectError::Layout)?;
    let low = u32::try_from(value & i64::from(u32::MAX)).map_err(|_| ObjectError::Layout)?;
    Ok(f64::from(high).mul_add(4_294_967_296.0, f64::from(low)))
}

fn real_to_f64(ctx: &ThreadContext, word: Word) -> Result<Option<f64>, ObjectError> {
    Ok(match classify_object(ctx, word) {
        ObjectRef::Fixnum(value) => Some(fixnum_to_f64(value)?),
        ObjectRef::DoubleFloat(_) => Some(double_value(ctx, DoubleFloat::from_word(word))?),
        ObjectRef::Bignum(_) => {
            let bignum = Bignum::from_word(word);
            let magnitude = bignum_limbs(ctx, bignum)?
                .iter()
                .rev()
                .fold(0.0_f64, |total, limb| {
                    total.mul_add(4_294_967_296.0, f64::from(*limb))
                });
            Some(if bignum_sign(ctx, bignum)? {
                -magnitude
            } else {
                magnitude
            })
        }
        ObjectRef::Ratio(_) => {
            let ratio = Ratio::from_word(word);
            let numerator = real_to_f64(ctx, ratio_numerator(ctx, ratio)?)?;
            let denominator = real_to_f64(ctx, ratio_denominator(ctx, ratio)?)?;
            numerator
                .zip(denominator)
                .map(|(numerator, denominator)| numerator / denominator)
        }
        _other => None,
    })
}

fn sleep(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let seconds = args.required(0)?;
    let Some(value) = real_to_f64(ctx, seconds)?.filter(|value| *value >= 0.0) else {
        return Err(type_error(
            ctx,
            runtime,
            seconds,
            &[TypeAtom::Symbol("REAL"), TypeAtom::Integer(0)],
        ));
    };
    // A finite value too large for `Duration`, or infinity, sleeps without end.
    let duration = Duration::try_from_secs_f64(value).unwrap_or(Duration::MAX);
    // A sleeping thread must not hold up a stop-the-world collection.
    ctx.thread_access().enter_native();
    std::thread::sleep(duration);
    ctx.thread_access().leave_native();
    Ok(Word::NIL)
}

fn integer_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    word: Word,
    minimum: i64,
    maximum: i64,
) -> Result<i64, ObjectError> {
    match word.as_fixnum() {
        Some(value) if (minimum..=maximum).contains(&value) => Ok(value),
        _outside => Err(type_error(
            ctx,
            runtime,
            word,
            &[
                TypeAtom::Symbol("INTEGER"),
                TypeAtom::Integer(minimum),
                TypeAtom::Integer(maximum),
            ],
        )),
    }
}

/// Convert a time zone, in hours west of GMT, to seconds.
fn zone_seconds(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    zone: Option<Word>,
) -> Result<i64, ObjectError> {
    let Some(zone) = zone else {
        crate::native_error::signal_native_load_error(
            ctx,
            runtime,
            "the default time zone is not available; pass a time zone",
        )?;
        return Err(ObjectError::TypeError);
    };
    let (numerator, denominator) = match classify_object(ctx, zone) {
        ObjectRef::Fixnum(hours) => (Some(hours), Some(1)),
        ObjectRef::Ratio(_) => {
            let ratio = Ratio::from_word(zone);
            (
                ratio_numerator(ctx, ratio)?.as_fixnum(),
                ratio_denominator(ctx, ratio)?.as_fixnum(),
            )
        }
        _other => (None, None),
    };
    numerator
        .zip(denominator)
        .and_then(|(numerator, denominator)| {
            let seconds = numerator.checked_mul(3600)?;
            (seconds % denominator == 0).then(|| seconds / denominator)
        })
        .filter(|seconds| (-86_400..=86_400).contains(seconds))
        .ok_or_else(|| {
            type_error(
                ctx,
                runtime,
                zone,
                &[
                    TypeAtom::Symbol("RATIONAL"),
                    TypeAtom::Integer(-24),
                    TypeAtom::Integer(24),
                ],
            )
        })
}

fn decode_universal_time(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let universal_time = integer_argument(ctx, runtime, args.required(0)?, 0, MAX_FIXNUM)?;
    let zone = args.get(1);
    let seconds_west = zone_seconds(ctx, runtime, zone)?;
    let decoded = calendar::decode(universal_time, seconds_west);
    let second = Word::fixnum(decoded.second);
    values.set(&[
        second,
        Word::fixnum(decoded.minute),
        Word::fixnum(decoded.hour),
        Word::fixnum(decoded.date),
        Word::fixnum(decoded.month),
        Word::fixnum(decoded.year),
        Word::fixnum(decoded.day_of_week),
        // Daylight saving time never applies to an explicit zone.
        Word::NIL,
        zone.ok_or(ObjectError::Layout)?,
    ]);
    Ok(second)
}

fn encode_universal_time(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let second = integer_argument(ctx, runtime, args.required(0)?, 0, 59)?;
    let minute = integer_argument(ctx, runtime, args.required(1)?, 0, 59)?;
    let hour = integer_argument(ctx, runtime, args.required(2)?, 0, 23)?;
    let month = integer_argument(ctx, runtime, args.required(4)?, 1, 12)?;
    let year = integer_argument(ctx, runtime, args.required(5)?, 0, MAX_FIXNUM)?;
    let current_year = calendar::decode(current_universal_time(), 0).year;
    let year = calendar::full_year(year, current_year);
    let date = integer_argument(
        ctx,
        runtime,
        args.required(3)?,
        1,
        calendar::days_in_month(year, month),
    )?;
    let seconds_west = zone_seconds(ctx, runtime, args.get(6))?;
    let Some(universal_time) =
        calendar::encode(second, minute, hour, date, month, year, seconds_west)
            .filter(|time| (0..=MAX_FIXNUM).contains(time))
    else {
        return Err(type_error(
            ctx,
            runtime,
            args.required(5)?,
            &[
                TypeAtom::Symbol("INTEGER"),
                TypeAtom::Integer(1900),
                TypeAtom::Symbol("*"),
            ],
        ));
    };
    let universal_time = Word::fixnum(universal_time);
    values.set(&[universal_time]);
    Ok(universal_time)
}

const fn parameter(name: &'static str) -> Parameter {
    Parameter {
        name: BuiltinName::new(name),
        ty: ParameterType::Any,
    }
}

const SECONDS: &[Parameter] = &[parameter("SECONDS")];
const UNIVERSAL_TIME: &[Parameter] = &[parameter("UNIVERSAL-TIME")];
const CALENDAR_TIME: &[Parameter] = &[
    parameter("SECOND"),
    parameter("MINUTE"),
    parameter("HOUR"),
    parameter("DATE"),
    parameter("MONTH"),
    parameter("YEAR"),
];
const TIME_ZONE: &[Parameter] = &[parameter("TIME-ZONE")];

pub fn register_builtins(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let identifier =
        |name| BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    let nullary = Builtin {
        lambda_list: LambdaList::fixed(NO_PARAMETERS),
        convention: BuiltinConvention::Direct(Arity::exact(0)),
    };
    for (name, function) in [
        (
            "GET-INTERNAL-REAL-TIME",
            get_internal_time as ncl_object::RustBuiltin,
        ),
        ("GET-INTERNAL-RUN-TIME", get_internal_time),
        ("GET-UNIVERSAL-TIME", get_universal_time),
    ] {
        runtime.register_builtin(
            ctx,
            identifier(name),
            BuiltinImplementation::direct(nullary, function),
        )?;
    }
    runtime.register_builtin(
        ctx,
        identifier("SLEEP"),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: LambdaList::fixed(SECONDS),
                convention: BuiltinConvention::Direct(Arity::exact(1)),
            },
            sleep,
        ),
    )?;
    for (name, required, function) in [
        (
            "DECODE-UNIVERSAL-TIME",
            UNIVERSAL_TIME,
            decode_universal_time as ncl_object::RustBuiltin,
        ),
        (
            "ENCODE-UNIVERSAL-TIME",
            CALENDAR_TIME,
            encode_universal_time,
        ),
    ] {
        runtime.register_builtin(
            ctx,
            identifier(name),
            BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_optional(required, TIME_ZONE),
                    convention: BuiltinConvention::Adapted,
                },
                function,
                |args| Ok(args.as_slice().to_vec()),
            ),
        )?;
    }

    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    let (symbol, _) =
        Package::from_word(package).intern(ctx, runtime, "INTERNAL-TIME-UNITS-PER-SECOND")?;
    set_symbol_value(ctx, symbol, Word::fixnum(INTERNAL_TIME_UNITS_PER_SECOND))?;
    set_symbol_constant(ctx, symbol, true)?;
    Ok(())
}
