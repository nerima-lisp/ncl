use ncl_object::{ObjectRef, Word, classify_object, real_to_f64};
use ncl_printer::PrintOptions;

use crate::executor::{
    ExecutionState, FormatError, FormatErrorKind, FormatOutput, ResolvedParameter,
};
use crate::model::Directive;

const MAX_PRECISION: usize = 10_000;

pub(super) fn number_value(
    state: &ExecutionState<'_>,
    word: Word,
    directive: &Directive,
) -> Result<Option<f64>, FormatError> {
    if !matches!(
        classify_object(state.ctx, word),
        ObjectRef::Fixnum(_)
            | ObjectRef::Bignum(_)
            | ObjectRef::Ratio(_)
            | ObjectRef::DoubleFloat(_)
    ) {
        return Ok(None);
    }
    real_to_f64(state.ctx, word)
        .map(Some)
        .map_err(|_| wrong_type(directive))
}

pub(super) fn exponential_core(
    value: f64,
    digits: usize,
    scale: i64,
    exponent_width: Option<usize>,
    exponent_char: char,
    directive: &Directive,
) -> Result<String, FormatError> {
    check_precision(digits, directive)?;
    if !value.is_finite() {
        return Ok(value.abs().to_string());
    }
    let scale = i32::try_from(scale).map_err(|_| invalid(directive))?;
    let digits_i32 = i32::try_from(digits).map_err(|_| invalid(directive))?;
    if scale > 0 && scale >= digits_i32.saturating_add(2) {
        return Err(invalid(directive));
    }
    if scale <= 0 && scale <= digits_i32.saturating_neg() {
        return Err(invalid(directive));
    }
    let magnitude = value.abs();
    let factor = 10.0_f64.powi(1_i32.saturating_sub(scale));
    if magnitude != 0.0 && (!factor.is_finite() || factor == 0.0) {
        return Ok(magnitude.to_string());
    }
    if !10.0_f64.powi(scale.saturating_abs()).is_finite() {
        return Err(invalid(directive));
    }
    let integer_digits = usize::try_from(scale).unwrap_or(0);
    let leading_zeros = usize::try_from(scale.saturating_neg()).unwrap_or(0);
    let significant = digits
        .checked_add(usize::from(scale > 0))
        .and_then(|count| count.checked_sub(leading_zeros))
        .ok_or_else(|| invalid(directive))?;
    let (decimal, order) =
        decimal_digits(magnitude, significant).ok_or_else(|| invalid(directive))?;
    let (integer, fraction) = decimal
        .split_at_checked(integer_digits)
        .ok_or_else(|| invalid(directive))?;
    let integer = if integer.is_empty() { "0" } else { integer };
    let leading_zeros = repeated('0', leading_zeros, directive)?;
    let body = format!("{integer}.{leading_zeros}{fraction}");
    let exponent = order
        .checked_add(1)
        .and_then(|exponent| exponent.checked_sub(scale))
        .ok_or_else(|| invalid(directive))?;
    let negative_exponent = exponent < 0;
    let exponent_digits = exponent.unsigned_abs().to_string();
    let padding = exponent_width
        .unwrap_or(0)
        .saturating_sub(exponent_digits.len());
    let exponent_sign = if negative_exponent { '-' } else { '+' };
    let mut result = String::new();
    result.push_str(&body);
    result.push(exponent_char);
    result.push(exponent_sign);
    result.push_str(&repeated('0', padding, directive)?);
    result.push_str(&exponent_digits);
    Ok(result)
}

pub(super) fn fixed_core(
    value: f64,
    precision: usize,
    minimum_integer: Option<usize>,
    trim: bool,
    directive: &Directive,
) -> Result<String, FormatError> {
    check_precision(precision, directive)?;
    if !value.is_finite() {
        return Ok(value.abs().to_string());
    }
    let text = format!("{:.*}", precision, value.abs());
    let (integer, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let integer_width = minimum_integer.unwrap_or(1);
    let mut integer = if integer.len() < integer_width {
        format!(
            "{}{}",
            repeated('0', integer_width - integer.len(), directive)?,
            integer
        )
    } else {
        integer.to_owned()
    };
    let mut fraction = fraction.to_owned();
    if trim {
        while fraction.ends_with('0') {
            fraction.pop();
        }
        if fraction.is_empty() {
            fraction.push('0');
        }
    }
    integer.push('.');
    integer.push_str(&fraction);
    Ok(integer)
}

pub(super) fn free_float(
    state: &mut ExecutionState<'_>,
    directive: &Directive,
    word: Word,
    value: f64,
) -> Result<String, FormatError> {
    if !value.is_finite() && matches!(classify_object(state.ctx, word), ObjectRef::DoubleFloat(_)) {
        let options = PrintOptions::new()
            .with_escape(false)
            .with_readably(false)
            .with_radix(false);
        return FormatOutput::render(state, word, &options, directive);
    }
    let mut magnitude = value.abs().to_string();
    if !magnitude.contains('.') {
        magnitude.push_str(".0");
    }
    Ok(magnitude)
}

// F/E/$ fall through ~wD to ~A for non-numbers, so minimum-width padding follows the value.
pub(super) fn fallback(
    directive: &Directive,
    state: &mut ExecutionState<'_>,
    output: &mut FormatOutput<'_>,
    word: Word,
    width: Option<usize>,
) -> Result<(), FormatError> {
    let width = width.unwrap_or(0);
    let options = state.print_options(false).with_radix(false).with_base(10);
    if width == 0 {
        return output.print(state, word, &options, directive);
    }
    let text = FormatOutput::render(state, word, &options, directive)?;
    let spaces = repeated(' ', width.saturating_sub(text.chars().count()), directive)?;
    let mut padded = text;
    padded.push_str(&spaces);
    output.write_str(&padded)
}

pub(super) fn scaled(value: f64, scale: i64, directive: &Directive) -> Result<f64, FormatError> {
    let scale = i32::try_from(scale).map_err(|_| invalid(directive))?;
    let factor = 10.0_f64.powi(scale);
    let scaled = value * factor;
    if factor.is_finite()
        && factor != 0.0
        && (scaled.is_finite() || scaled == 0.0 || !value.is_finite())
    {
        Ok(scaled)
    } else {
        Err(invalid(directive))
    }
}

pub(super) fn field(
    text: String,
    width: Option<usize>,
    pad: char,
    overflow: Option<char>,
    directive: &Directive,
) -> Result<String, FormatError> {
    let Some(width) = width else { return Ok(text) };
    let length = text.chars().count();
    if length > width {
        if let Some(character) = overflow {
            return repeated(character, width, directive);
        }
        return Ok(text);
    }
    let mut result = repeated(pad, width - length, directive)?;
    result.push_str(&text);
    Ok(result)
}

pub(super) fn decimal_order(value: f64) -> Option<i32> {
    if value == 0.0 {
        return Some(1);
    }
    decimal_exponent(value).and_then(|exponent| exponent.checked_add(1))
}

/// The first `count` significant decimal digits of `magnitude` and the power of
/// ten of the first one. Digits past the shortest round-tripping form are zeros.
fn decimal_digits(magnitude: f64, count: usize) -> Option<(String, i32)> {
    let split = |text: String| {
        let (mantissa, order) = text.split_once('e')?;
        Some((mantissa.replace('.', ""), order.parse::<i32>().ok()?))
    };
    let (mut digits, order) = split(format!("{magnitude:e}"))?;
    if digits.len() > count {
        let precision = count.checked_sub(1)?;
        return split(format!("{magnitude:.precision$e}"));
    }
    digits.extend(std::iter::repeat_n('0', count - digits.len()));
    Some((digits, order))
}

fn decimal_exponent(value: f64) -> Option<i32> {
    let text = format!("{:e}", value.abs());
    text.rsplit_once('e')?.1.parse().ok()
}

pub(super) fn significant_digits(value: f64) -> usize {
    let mut digits: String = value
        .abs()
        .to_string()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    while digits.starts_with('0') && digits.len() > 1 {
        digits.remove(0);
    }
    while digits.ends_with('0') && digits.len() > 1 {
        digits.pop();
    }
    digits.len().max(1)
}

pub(super) fn shortest_fraction_digits(value: f64) -> usize {
    let text = value.abs().to_string();
    let mantissa = text
        .split_once('e')
        .or_else(|| text.split_once('E'))
        .map_or(text.as_str(), |(mantissa, _)| mantissa);
    mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len())
}

pub(super) fn default_fixed_precision(value: f64, width: usize, force_sign: bool) -> usize {
    let integer_width = value.abs().trunc().to_string().len().max(1);
    let reserved = integer_width
        .saturating_add(sign(value, force_sign).len())
        .saturating_add(1);
    let precision = width.saturating_sub(reserved);
    if precision == 0 && value.abs() < 1.0 && width > sign(value, force_sign).len() + 1 {
        1
    } else {
        precision
    }
}

pub(super) fn default_exponential_precision(value: f64, scale: i64) -> usize {
    let significant = i64::try_from(significant_digits(value)).unwrap_or(i64::MAX);
    let precision = if scale > 0 {
        significant.saturating_sub(1).max(scale.saturating_sub(1))
    } else {
        significant.saturating_sub(scale)
    }
    .max(1);
    usize::try_from(precision).unwrap_or(MAX_PRECISION)
}

pub(super) fn signed(text: &str, value: f64, force: bool) -> String {
    format!("{}{text}", sign(value, force))
}

pub(super) const fn sign(value: f64, force: bool) -> &'static str {
    if value.is_sign_negative() {
        "-"
    } else if force {
        "+"
    } else {
        ""
    }
}

pub(super) fn integer_parameter(
    parameters: &[ResolvedParameter],
    index: usize,
    directive: &Directive,
) -> Result<Option<usize>, FormatError> {
    match parameters.get(index) {
        None | Some(ResolvedParameter::Unsupplied) => Ok(None),
        Some(ResolvedParameter::Integer(value)) => usize::try_from(*value)
            .map(Some)
            .map_err(|_| invalid(directive)),
        Some(ResolvedParameter::Character(_)) => Err(invalid(directive)),
    }
}

pub(super) fn signed_parameter(
    parameters: &[ResolvedParameter],
    index: usize,
    default: i64,
    directive: &Directive,
) -> Result<i64, FormatError> {
    match parameters.get(index) {
        None | Some(ResolvedParameter::Unsupplied) => Ok(default),
        Some(ResolvedParameter::Integer(value)) => Ok(*value),
        Some(ResolvedParameter::Character(_)) => Err(invalid(directive)),
    }
}

pub(super) fn character_parameter(
    parameters: &[ResolvedParameter],
    index: usize,
    default: char,
    directive: &Directive,
) -> Result<char, FormatError> {
    match parameters.get(index) {
        None | Some(ResolvedParameter::Unsupplied) => Ok(default),
        Some(ResolvedParameter::Character(value)) => Ok(*value),
        Some(ResolvedParameter::Integer(_)) => Err(invalid(directive)),
    }
}

pub(super) fn optional_character(
    parameters: &[ResolvedParameter],
    index: usize,
    directive: &Directive,
) -> Result<Option<char>, FormatError> {
    match parameters.get(index) {
        None | Some(ResolvedParameter::Unsupplied) => Ok(None),
        Some(ResolvedParameter::Character(value)) => Ok(Some(*value)),
        Some(ResolvedParameter::Integer(_)) => Err(invalid(directive)),
    }
}

pub(super) const fn check_precision(
    value: usize,
    directive: &Directive,
) -> Result<(), FormatError> {
    if value > MAX_PRECISION {
        Err(invalid(directive))
    } else {
        Ok(())
    }
}

pub(super) fn repeated(
    character: char,
    count: usize,
    directive: &Directive,
) -> Result<String, FormatError> {
    let size = count
        .checked_mul(character.len_utf8())
        .ok_or_else(|| invalid(directive))?;
    let mut result = String::new();
    result
        .try_reserve_exact(size)
        .map_err(|_| invalid(directive))?;
    for _ in 0..count {
        result.push(character);
    }
    Ok(result)
}

pub(super) const fn invalid(directive: &Directive) -> FormatError {
    FormatError::at(directive, FormatErrorKind::InvalidParameter)
}

const fn wrong_type(directive: &Directive) -> FormatError {
    FormatError::at(directive, FormatErrorKind::WrongArgumentType)
}
