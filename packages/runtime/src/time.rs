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
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let time = current_internal_time();
    values.set(&[time]);
    Ok(time)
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
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let time = Word::fixnum(current_universal_time());
    values.set(&[time]);
    Ok(time)
}

/// `value` rounded to the nearest `f64`; both halves convert exactly.
fn fixnum_to_f64(value: i64) -> f64 {
    let [byte0, byte1, byte2, byte3, byte4, byte5, byte6, byte7] = value.to_le_bytes();
    let low = u32::from_le_bytes([byte0, byte1, byte2, byte3]);
    let high = i32::from_le_bytes([byte4, byte5, byte6, byte7]);
    f64::from(high).mul_add(4_294_967_296.0, f64::from(low))
}

/// The most significant limbs that decide an `f64`: 65 bits or more.
const SIGNIFICANT_LIMBS: usize = 3;

/// An integer as `mantissa * 2^exponent`, with a finite mantissa whatever the
/// length of the integer.
fn scaled_integer(ctx: &ThreadContext, word: Word) -> Result<Option<(f64, i32)>, ObjectError> {
    let ObjectRef::Bignum(_) = classify_object(ctx, word) else {
        return Ok(word.as_fixnum().map(|value| (fixnum_to_f64(value), 0)));
    };
    let bignum = Bignum::from_word(word);
    let limbs = bignum_limbs(ctx, bignum)?;
    let dropped = limbs.len().saturating_sub(SIGNIFICANT_LIMBS);
    let magnitude = limbs
        .iter()
        .skip(dropped)
        .rev()
        .fold(0.0_f64, |total, limb| {
            total.mul_add(4_294_967_296.0, f64::from(*limb))
        });
    let mantissa = if bignum_sign(ctx, bignum)? {
        -magnitude
    } else {
        magnitude
    };
    let exponent = i32::try_from(dropped).map_or(i32::MAX, |count| count.saturating_mul(32));
    Ok(Some((mantissa, exponent)))
}

fn real_to_f64(ctx: &ThreadContext, word: Word) -> Result<Option<f64>, ObjectError> {
    Ok(match classify_object(ctx, word) {
        ObjectRef::DoubleFloat(_) => Some(double_value(ctx, DoubleFloat::from_word(word))?),
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) => {
            scaled_integer(ctx, word)?.map(|(mantissa, exponent)| mantissa * 2.0_f64.powi(exponent))
        }
        ObjectRef::Ratio(_) => {
            let ratio = Ratio::from_word(word);
            let numerator = scaled_integer(ctx, ratio_numerator(ctx, ratio)?)?;
            let denominator = scaled_integer(ctx, ratio_denominator(ctx, ratio)?)?;
            numerator
                .zip(denominator)
                .map(|((numerator, high), (denominator, low))| {
                    let quotient = numerator / denominator * 2.0_f64.powi(high.saturating_sub(low));
                    // A negative ratio keeps its sign where it would round to zero.
                    if numerator < 0.0 {
                        quotient.min(-f64::MIN_POSITIVE)
                    } else {
                        quotient
                    }
                })
        }
        _other => None,
    })
}

fn sleep(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let &[seconds] = args.as_slice() else {
        return Err(ObjectError::Layout);
    };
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
    values.set(&[Word::NIL]);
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

/// `(and (rational -24 24) (not (eql datum)))`.
const TIME_ZONE_TYPE: &[TypeAtom] = &[
    TypeAtom::Symbol("AND"),
    TypeAtom::List(&[
        TypeAtom::Symbol("RATIONAL"),
        TypeAtom::Integer(-24),
        TypeAtom::Integer(24),
    ]),
    TypeAtom::List(&[
        TypeAtom::Symbol("NOT"),
        TypeAtom::List(&[TypeAtom::Symbol("EQL"), TypeAtom::Datum]),
    ]),
];

/// Convert a time zone, in hours west of GMT, to seconds.
fn zone_seconds(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    zone: Word,
) -> Result<i64, ObjectError> {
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
            // A zone such as 1/7 lies in the range without being a multiple
            // of 1/3600, so the expected type also rules out the datum.
            type_error(ctx, runtime, zone, TIME_ZONE_TYPE)
        })
}

/// An omitted time zone is UTC: zone 0 without daylight saving time.
const DEFAULT_TIME_ZONE: Word = Word::fixnum(0);

/// Return the nine decoded time values for `zone`, `seconds_west` of GMT.
fn set_decoded_time(
    values: &mut MultipleValues,
    universal_time: i64,
    seconds_west: i64,
    zone: Word,
) -> Word {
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
        // Daylight saving time never applies to a numeric zone.
        Word::NIL,
        zone,
    ]);
    second
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "RustBuiltin callbacks require the Result<Word, ObjectError> signature."
)]
fn get_decoded_time(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(set_decoded_time(
        values,
        current_universal_time(),
        0,
        DEFAULT_TIME_ZONE,
    ))
}

fn decode_universal_time(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let &[universal_time, ref options @ ..] = args.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let universal_time = integer_argument(ctx, runtime, universal_time, 0, MAX_FIXNUM)?;
    let zone = options.first().copied().unwrap_or(DEFAULT_TIME_ZONE);
    let seconds_west = zone_seconds(ctx, runtime, zone)?;
    Ok(set_decoded_time(values, universal_time, seconds_west, zone))
}

fn encode_universal_time(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let &[
        second,
        minute,
        hour,
        date,
        month,
        year_word,
        ref options @ ..,
    ] = args.as_slice()
    else {
        return Err(ObjectError::Layout);
    };
    let second = integer_argument(ctx, runtime, second, 0, 59)?;
    let minute = integer_argument(ctx, runtime, minute, 0, 59)?;
    let hour = integer_argument(ctx, runtime, hour, 0, 23)?;
    let month = integer_argument(ctx, runtime, month, 1, 12)?;
    let year = integer_argument(ctx, runtime, year_word, 0, MAX_FIXNUM)?;
    let current_year = calendar::decode(current_universal_time(), 0).year;
    let year = calendar::full_year(year, current_year);
    let date = integer_argument(ctx, runtime, date, 1, calendar::days_in_month(year, month))?;
    let zone = options.first().copied().unwrap_or(DEFAULT_TIME_ZONE);
    let seconds_west = zone_seconds(ctx, runtime, zone)?;
    let Some(universal_time) =
        calendar::encode(second, minute, hour, date, month, year, seconds_west)
            .filter(|time| (0..=MAX_FIXNUM).contains(time))
    else {
        return Err(type_error(
            ctx,
            runtime,
            year_word,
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

macro_rules! parameter {
    ($name:literal) => {
        Parameter {
            name: BuiltinName::new($name),
            ty: ParameterType::Any,
        }
    };
}

const SECONDS: &[Parameter] = &[parameter!("SECONDS")];
const UNIVERSAL_TIME: &[Parameter] = &[parameter!("UNIVERSAL-TIME")];
const CALENDAR_TIME: &[Parameter] = &[
    parameter!("SECOND"),
    parameter!("MINUTE"),
    parameter!("HOUR"),
    parameter!("DATE"),
    parameter!("MONTH"),
    parameter!("YEAR"),
];
const TIME_ZONE: &[Parameter] = &[parameter!("TIME-ZONE")];

pub fn register_builtins(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let identifier =
        |name| BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    let nullary = Builtin {
        lambda_list: LambdaList::fixed(NO_PARAMETERS),
        convention: BuiltinConvention::Direct(Arity::exact(0)),
    };
    let clocks: [(&str, ncl_object::RustBuiltin); 4] = [
        ("GET-DECODED-TIME", get_decoded_time),
        ("GET-INTERNAL-REAL-TIME", get_internal_time),
        ("GET-INTERNAL-RUN-TIME", get_internal_time),
        ("GET-UNIVERSAL-TIME", get_universal_time),
    ];
    let clocks =
        clocks.map(|(name, function)| (name, BuiltinImplementation::direct(nullary, function)));
    let sleep = BuiltinImplementation::direct(
        Builtin {
            lambda_list: LambdaList::fixed(SECONDS),
            convention: BuiltinConvention::Direct(Arity::exact(1)),
        },
        sleep,
    );
    let calendar_builtins: [(&str, &'static [Parameter], ncl_object::RustBuiltin); 2] = [
        (
            "DECODE-UNIVERSAL-TIME",
            UNIVERSAL_TIME,
            decode_universal_time,
        ),
        (
            "ENCODE-UNIVERSAL-TIME",
            CALENDAR_TIME,
            encode_universal_time,
        ),
    ];
    let calendar_builtins = calendar_builtins.map(|(name, required, function)| {
        let implementation = BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_optional(required, TIME_ZONE),
                convention: BuiltinConvention::Adapted,
            },
            function,
            |args| Ok(args.as_slice().to_vec()),
        );
        (name, implementation)
    });
    clocks
        .into_iter()
        .chain([("SLEEP", sleep)])
        .chain(calendar_builtins)
        .try_for_each(|(name, implementation)| {
            runtime
                .register_builtin(ctx, identifier(name), implementation)
                .map(drop)
        })
        .and_then(|()| define_time_units(ctx, runtime))
}

fn define_time_units(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    Package::from_word(package)
        .intern(ctx, runtime, "INTERNAL-TIME-UNITS-PER-SECOND")
        .and_then(|(symbol, _)| {
            set_symbol_value(ctx, symbol, Word::fixnum(INTERNAL_TIME_UNITS_PER_SECOND))
                .and_then(|()| set_symbol_constant(ctx, symbol, true))
        })
}
