//! Number token parsing: potential-number recognition and construction.

use ncl_object::{
    HeapRootedWord, Runtime, ThreadContext, Word, make_bignum_from_limbs, make_double, make_ratio,
};

use crate::error::ReadError;
use crate::reader::FloatFormat;

mod magnitude;

use magnitude::Magnitude;

/// The largest fixnum value (`most-positive-fixnum`).
const MAX_FIXNUM: u64 = (1_u64 << 62) - 1;
/// The smallest fixnum value (`most-negative-fixnum`).
const MIN_FIXNUM_MAGNITUDE: u64 = 1_u64 << 62;

/// Numeric value of a digit character in a base, or `None`.
pub fn digit_value(ch: char, base: u32) -> Option<u32> {
    let value = match ch {
        '0'..='9' => u32::from(ch) - u32::from('0'),
        'a'..='z' => u32::from(ch) - u32::from('a') + 10,
        'A'..='Z' => u32::from(ch) - u32::from('A') + 10,
        _ => return None,
    };
    (value < base).then_some(value)
}

/// The shape of a potential-number token and its split points.
#[derive(Clone, Copy, Debug)]
enum NumberShape {
    /// `[sign] digit+` in the read base.
    Integer,
    /// `[sign] digit+ .`, decimal whatever the read base (CLHS 2.3.2.1.1).
    DecimalInteger,
    /// `[sign] digit+ / digit+` in the read base.
    Ratio,
    /// A float with optional exponent; split points are byte-free char indices.
    Float,
}

/// Scan a token and return its shape, or `None` when it is not a potential number.
fn scan_number(token: &[char], base: u32) -> Option<NumberShape> {
    if token.is_empty() {
        return None;
    }
    let mut index = 0;
    let n = token.len();
    let has_sign = matches!(token.first(), Some('+' | '-'));

    if has_sign {
        index += 1;
    }

    let mut digits_before = 0_usize;
    while token
        .get(index)
        .and_then(|ch| digit_value(*ch, base))
        .is_some()
    {
        digits_before += 1;
        index += 1;
    }

    if token.get(index) == Some(&'/') {
        if digits_before == 0 {
            return None;
        }
        index += 1;
        let mut digits_after = 0_usize;
        while token
            .get(index)
            .and_then(|ch| digit_value(*ch, base))
            .is_some()
        {
            digits_after += 1;
            index += 1;
        }
        if digits_after == 0 || index != n {
            return None;
        }
        return Some(NumberShape::Ratio);
    }

    let mut has_dot = false;
    let mut has_digits_after_dot = false;
    if token.get(index) == Some(&'.') {
        has_dot = true;
        index += 1;
        while token
            .get(index)
            .and_then(|ch| digit_value(*ch, base))
            .is_some()
        {
            has_digits_after_dot = true;
            index += 1;
        }
    }

    let mut has_exponent = false;
    if base == 10
        && (digits_before > 0 || has_dot || has_sign)
        && let Some(marker) = token.get(index).copied()
        && matches!(
            marker,
            'e' | 'E' | 's' | 'S' | 'f' | 'F' | 'd' | 'D' | 'l' | 'L'
        )
    {
        has_exponent = true;
        index += 1;
        if matches!(token.get(index), Some('+' | '-')) {
            index += 1;
        }
        let mut exp_digits = 0_usize;
        while token
            .get(index)
            .and_then(|ch| digit_value(*ch, 10))
            .is_some()
        {
            exp_digits += 1;
            index += 1;
        }
        if exp_digits == 0 {
            // A bare exponent marker after integer digits is also used in symbol names.
            return (index == n && has_dot).then_some(NumberShape::Float);
        }
        if index != n {
            return None;
        }
    }

    if index != n {
        return None;
    }

    if has_dot && has_digits_after_dot {
        return Some(NumberShape::Float);
    }
    if has_exponent {
        return Some(NumberShape::Float);
    }
    if has_dot && !has_digits_after_dot {
        // A trailing dot is an integer: "123." reads as 123.
        return (digits_before > 0).then_some(NumberShape::DecimalInteger);
    }
    if digits_before == 0 {
        return None;
    }
    Some(NumberShape::Integer)
}

/// Parse a potential-number token into a number object, or `None` when the
/// token is not a number (the caller then reads a symbol). Integers and ratios
/// use the read base; floats and dotted integers are decimal.
///
/// # Errors
/// Returns a [`ReadError`] when the token is numeric but malformed or its value
/// cannot be represented.
pub fn parse_number(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    token: &[char],
    base: u32,
    float_format: FloatFormat,
) -> Result<Option<Word>, ReadError> {
    if let Some(rational) = parse_rational(ctx, runtime, token, base)? {
        return Ok(Some(rational));
    }
    match scan_number(token, 10) {
        Some(NumberShape::DecimalInteger) => parse_integer_chars(ctx, runtime, token, 10).map(Some),
        Some(NumberShape::Float) => parse_float(ctx, runtime, token, float_format).map(Some),
        Some(NumberShape::Integer | NumberShape::Ratio) | None => Ok(None),
    }
}

/// Parse an integer or a ratio written in `base`, or `None` when `token` is
/// neither.
///
/// # Errors
/// Returns [`ReadError::InvalidNumber`] for a zero denominator.
pub fn parse_rational(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    token: &[char],
    base: u32,
) -> Result<Option<Word>, ReadError> {
    match scan_number(token, base) {
        Some(NumberShape::Integer) => parse_integer_chars(ctx, runtime, token, base).map(Some),
        Some(NumberShape::Ratio) => parse_ratio(ctx, runtime, token, base).map(Some),
        Some(NumberShape::DecimalInteger | NumberShape::Float) | None => Ok(None),
    }
}

/// Parse a ratio token into its canonical rational: lowest terms, and an
/// integer when the denominator divides the numerator (CLHS 2.3.2.1.2).
fn parse_ratio(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    token: &[char],
    base: u32,
) -> Result<Word, ReadError> {
    let (negative, digits) = split_sign(token);
    let mut parts = digits.splitn(2, |ch| *ch == '/');
    let numerator = Magnitude::from_digits(parts.next().unwrap_or_default(), base);
    let denominator = Magnitude::from_digits(parts.next().unwrap_or_default(), base);
    if denominator.is_zero() {
        return Err(ReadError::InvalidNumber(collect(token)));
    }
    if numerator.is_zero() {
        return Ok(Word::fixnum(0));
    }
    let (numerator, denominator) = numerator.reduce(&denominator);
    let numerator = make_integer(ctx, runtime, negative, &numerator)?;
    if denominator.is_one() {
        return Ok(numerator);
    }
    let numerator = HeapRootedWord::new(ctx, numerator)?;
    let denominator = make_integer(ctx, runtime, false, &denominator)?;
    Ok(make_ratio(ctx, runtime, numerator.get(), denominator)?.into())
}

/// Split a numeric token into whether it is negative and its digits.
const fn split_sign(token: &[char]) -> (bool, &[char]) {
    match token {
        ['-', digits @ ..] => (true, digits),
        ['+', digits @ ..] | digits => (false, digits),
    }
}

/// Parse a signed integer token (with an optional trailing dot) in `base`.
fn parse_integer_chars(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    token: &[char],
    base: u32,
) -> Result<Word, ReadError> {
    let (negative, digits) = split_sign(token);
    let digits = digits.strip_suffix(&['.']).unwrap_or(digits);
    let magnitude = Magnitude::from_digits(digits, base);
    make_integer(ctx, runtime, negative, &magnitude)
}

/// Build the integer with the given sign and magnitude.
fn make_integer(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    negative: bool,
    magnitude: &Magnitude,
) -> Result<Word, ReadError> {
    let limit = if negative {
        MIN_FIXNUM_MAGNITUDE
    } else {
        MAX_FIXNUM
    };
    if let Some(value) = magnitude.to_u64().filter(|value| *value <= limit)
        && let Ok(value) = i64::try_from(value)
    {
        return Ok(Word::fixnum(if negative { -value } else { value }));
    }
    Ok(make_bignum_from_limbs(ctx, runtime, negative, magnitude.limbs())?.into())
}

fn parse_float(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    token: &[char],
    float_format: FloatFormat,
) -> Result<Word, ReadError> {
    let mut normalized = String::with_capacity(token.len());
    let mut marker: Option<char> = None;
    for &ch in token {
        match ch {
            'e' | 'E' => {
                normalized.push('e');
                marker.get_or_insert('e');
            }
            's' | 'S' | 'f' | 'F' | 'd' | 'D' | 'l' | 'L' => {
                normalized.push('e');
                marker = Some(ch);
            }
            _ => normalized.push(ch),
        }
    }
    let target = match marker.map(|marker| marker.to_ascii_lowercase()) {
        Some('s' | 'f') => FloatFormat::SingleFloat,
        Some('d' | 'l') => FloatFormat::DoubleFloat,
        _ => float_format,
    };
    let value: f64 = normalized
        .parse()
        .map_err(|_| ReadError::InvalidNumber(normalized))?;

    // NCL stores every selected float format in its single DoubleFloat object representation.
    match target {
        FloatFormat::SingleFloat | FloatFormat::DoubleFloat => {
            Ok(make_double(ctx, runtime, value)?.into())
        }
    }
}

fn collect(token: &[char]) -> String {
    token.iter().collect()
}

/// `(parse-integer string :start start :end end :radix radix)`.
///
/// Returns the integer and an index into `string`: `end`, or, with
/// `junk_allowed`, the index of the character that stopped the parse. The
/// integer is `None` only when `junk_allowed` admits input without digits.
///
/// # Errors
/// Returns [`ReadError::InvalidBase`] for an out-of-range radix and
/// [`ReadError::InvalidNumber`] when `junk_allowed` is false and the bounded
/// text is not an integer surrounded by optional whitespace.
pub fn parse_integer(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    string: &str,
    radix: Option<u32>,
    start: Option<usize>,
    end: Option<usize>,
    junk_allowed: bool,
) -> Result<(Option<Word>, usize), ReadError> {
    let radix = radix.unwrap_or(10);
    if !(2..=36).contains(&radix) {
        return Err(ReadError::InvalidBase(radix));
    }
    let chars: Vec<char> = string.chars().collect();
    let end = end.unwrap_or(chars.len()).min(chars.len());
    let skip = |mut index: usize, accepts: &dyn Fn(char) -> bool| {
        while index < end && chars.get(index).is_some_and(|ch| accepts(*ch)) {
            index += 1;
        }
        index
    };
    let is_whitespace = |ch: char| matches!(ch, ' ' | '\t' | '\n' | '\x0c' | '\r');
    let is_digit = |ch: char| digit_value(ch, radix).is_some();

    let sign_start = skip(start.unwrap_or(0).min(end), &is_whitespace);
    let signed = sign_start < end && matches!(chars.get(sign_start), Some('+' | '-'));
    let digits_start = sign_start + usize::from(signed);
    let digits_end = skip(digits_start, &is_digit);
    let found = digits_end > digits_start;
    if !junk_allowed && (!found || skip(digits_end, &is_whitespace) < end) {
        return Err(ReadError::InvalidNumber(string.to_owned()));
    }
    if !found {
        return Ok((None, digits_end));
    }
    let token = chars
        .get(sign_start..digits_end)
        .ok_or_else(|| ReadError::InvalidNumber(string.to_owned()))?;
    let integer = parse_integer_chars(ctx, runtime, token, radix)?;
    Ok((Some(integer), if junk_allowed { digits_end } else { end }))
}
