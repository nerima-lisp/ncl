//! How a file stream encodes one element: a character, or an integer of a fixed width.

use super::symbol_text;
use ncl_object::{
    Bignum, ObjectError, ObjectRef, Runtime, ThreadContext, Word, bignum_limbs, bignum_sign, car,
    cdr, classify_object, make_bignum_from_limbs,
};

/// The format of an integer type without a lower bound.
const OPEN_LOW: ElementFormat = ElementFormat {
    signed: true,
    bits: 63,
};
/// The format of an integer type without an upper bound.
const OPEN_HIGH: ElementFormat = ElementFormat {
    signed: false,
    bits: 63,
};
const OCTET: ElementFormat = ElementFormat {
    signed: false,
    bits: 8,
};
/// The widest element a stream transfers, which bounds the buffer one operation allocates.
const MAXIMUM_BITS: usize = 1 << 16;
const FIXNUM_RANGE: std::ops::Range<i64> = -(1 << 62)..(1 << 62);

/// A binary element, stored little-endian in two's complement and in whole octets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ElementFormat {
    signed: bool,
    /// The bits that hold the value, without the sign bit.
    bits: usize,
}

impl ElementFormat {
    /// The octets one element occupies.
    pub fn octets(self) -> usize {
        (self.bits + usize::from(self.signed)).div_ceil(8).max(1)
    }

    /// The smallest format of a little-endian number in two's complement.
    fn of(octets: &[u8]) -> Self {
        let signed = is_negative(octets);
        let bits = (0..octets.len() * 8)
            .rev()
            .find(|index| bit(octets, *index) != signed)
            .map_or(0, |index| index + 1);
        Self { signed, bits }
    }

    /// The format that holds the values of both `self` and `other`.
    fn or(self, other: Self) -> Self {
        Self {
            signed: self.signed || other.signed,
            bits: self.bits.max(other.bits),
        }
    }

    /// The fixnum that stands for a format in the state of a stream; zero is a character.
    pub fn code(format: Option<Self>) -> Result<i64, ObjectError> {
        let Some(Self { signed, bits }) = format else {
            return Ok(0);
        };
        let code = i64::try_from(bits + 1).map_err(|_| ObjectError::Layout)?;
        Ok(if signed { -code } else { code })
    }

    /// The format behind a [`Self::code`]. Octet operations on a character stream use octets.
    pub fn from_code(code: i64) -> Result<Self, ObjectError> {
        if code == 0 {
            return Ok(OCTET);
        }
        let bits = usize::try_from(code.unsigned_abs() - 1).map_err(|_| ObjectError::Layout)?;
        Ok(Self {
            signed: code < 0,
            bits,
        })
    }

    /// The octets of `value`, or `None` when it is not an integer of this format.
    pub fn encode(self, ctx: &ThreadContext, value: Word) -> Result<Option<Vec<u8>>, ObjectError> {
        let Some(mut octets) = integer_octets(ctx, value)? else {
            return Ok(None);
        };
        let negative = is_negative(&octets);
        let needed = Self::of(&octets);
        let fits = needed.bits <= self.bits && (self.signed || !negative);
        octets.resize(self.octets(), if negative { 0xff } else { 0 });
        Ok(fits.then_some(octets))
    }

    /// The integer that `octets`, one whole element, stands for.
    pub fn decode(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        mut octets: Vec<u8>,
    ) -> Result<Word, ObjectError> {
        let negative = self.signed && is_negative(&octets);
        if negative {
            negate(&mut octets);
        }
        let mut limbs = octets
            .chunks(4)
            .map(|chunk| {
                chunk
                    .iter()
                    .rev()
                    .fold(0_u32, |limb, octet| (limb << 8) | u32::from(*octet))
            })
            .collect::<Vec<_>>();
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        if let Some(value) = small_integer(negative, &limbs) {
            return Ok(Word::fixnum(value));
        }
        Ok(make_bignum_from_limbs(ctx, runtime, negative, &limbs)?.into())
    }
}

/// Bit `index` of a little-endian number.
fn bit(octets: &[u8], index: usize) -> bool {
    octets
        .get(index / 8)
        .is_some_and(|octet| octet & (1 << (index % 8)) != 0)
}

fn is_negative(octets: &[u8]) -> bool {
    octets.last().is_some_and(|octet| octet & 0x80 != 0)
}

/// Replace a little-endian number with its two's complement negation.
fn negate(octets: &mut [u8]) {
    let mut carry = true;
    for octet in octets {
        let (value, overflow) = (!*octet).overflowing_add(u8::from(carry));
        *octet = value;
        carry = overflow;
    }
}

/// The value of at most two limbs when it is a fixnum.
fn small_integer(negative: bool, limbs: &[u32]) -> Option<i64> {
    if limbs.len() > 2 {
        return None;
    }
    let magnitude = limbs
        .iter()
        .rev()
        .fold(0_u64, |value, limb| (value << 32) | u64::from(*limb));
    let magnitude = i64::try_from(magnitude).ok()?;
    let value = if negative { -magnitude } else { magnitude };
    FIXNUM_RANGE.contains(&value).then_some(value)
}

/// A bignum in two's complement with a whole octet of sign.
fn bignum_octets(ctx: &ThreadContext, value: Bignum) -> Result<Vec<u8>, ObjectError> {
    let mut octets = bignum_limbs(ctx, value)?
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    octets.push(0);
    if bignum_sign(ctx, value)? {
        negate(&mut octets);
    }
    Ok(octets)
}

/// The integer `value` in two's complement, or `None` for any other object.
fn integer_octets(ctx: &ThreadContext, value: Word) -> Result<Option<Vec<u8>>, ObjectError> {
    match classify_object(ctx, value) {
        ObjectRef::Fixnum(value) => Ok(Some(value.to_le_bytes().to_vec())),
        ObjectRef::Bignum(value) => bignum_octets(ctx, Bignum::from_word(value)).map(Some),
        _ => Ok(None), // check-added-lines: allow(wildcard) only integers have octets
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Up,
    Down,
}

/// The format of one bound of `(INTEGER low high)`, or `None` when it is left open.
/// An exclusive bound is moved by `inward`.
fn bound_format(
    ctx: &ThreadContext,
    bound: Option<Word>,
    inward: Step,
) -> Result<Option<ElementFormat>, ObjectError> {
    let Some(bound) = bound else {
        return Ok(None);
    };
    if !matches!(classify_object(ctx, bound), ObjectRef::Cons(_)) {
        return Ok(integer_octets(ctx, bound)?.map(|octets| ElementFormat::of(&octets)));
    }
    let octets = integer_octets(ctx, car(ctx, bound)?)?;
    Ok(octets.map(|octets| ElementFormat::of(&stepped(octets, inward))))
}

/// The number one above a little-endian number, or one below it.
///
/// The numbers of [`integer_octets`] leave a spare sign bit, so the result always fits.
fn stepped(mut octets: Vec<u8>, step: Step) -> Vec<u8> {
    for octet in &mut octets {
        let (value, carry) = match step {
            Step::Up => octet.overflowing_add(1),
            Step::Down => octet.overflowing_sub(1),
        };
        *octet = value;
        if !carry {
            break;
        }
    }
    octets
}

/// The width given to `(UNSIGNED-BYTE width)` and its relatives, eight when it is left open.
fn width(ctx: &ThreadContext, argument: Option<Word>) -> Result<usize, ObjectError> {
    match argument {
        Some(word) if word.as_fixnum().is_some() => word
            .as_fixnum()
            .and_then(|width| usize::try_from(width).ok())
            .filter(|width| (1..=MAXIMUM_BITS).contains(width))
            .ok_or(ObjectError::TypeError),
        Some(word) if symbol_text(ctx, word)? != "*" => Err(ObjectError::TypeError),
        Some(_) | None => Ok(8),
    }
}

fn arguments(ctx: &ThreadContext, list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut words = Vec::new();
    let mut rest = cdr(ctx, list)?;
    while rest != Word::NIL {
        words.push(car(ctx, rest)?);
        rest = cdr(ctx, rest)?;
    }
    Ok(words)
}

/// The format of the elements of `element_type`, or `None` when they are characters.
///
/// The caller expands the names `DEFTYPE` defines. A type this function does not know transfers
/// octets.
pub fn element_format(
    ctx: &ThreadContext,
    element_type: Word,
) -> Result<Option<ElementFormat>, ObjectError> {
    let unsigned = |bits| ElementFormat {
        signed: false,
        bits,
    };
    let signed = |bits| ElementFormat { signed: true, bits };
    if !matches!(classify_object(ctx, element_type), ObjectRef::Cons(_)) {
        return Ok(match symbol_text(ctx, element_type)?.as_str() {
            "CHARACTER" | "BASE-CHAR" | "STANDARD-CHAR" | "EXTENDED-CHAR" => None,
            "BIT" => Some(unsigned(1)),
            "SIGNED-BYTE" => Some(signed(7)),
            "FIXNUM" | "INTEGER" => Some(OPEN_LOW),
            _ => Some(OCTET), // check-added-lines: allow(wildcard) other types transfer octets
        });
    }
    let operator = symbol_text(ctx, car(ctx, element_type)?)?;
    let arguments = arguments(ctx, element_type)?;
    let first = arguments.first().copied();
    Ok(Some(match operator.as_str() {
        "UNSIGNED-BYTE" => unsigned(width(ctx, first)?),
        "SIGNED-BYTE" => signed(width(ctx, first)? - 1),
        "MOD" => {
            let limit = first.map(|limit| integer_octets(ctx, limit)).transpose()?;
            let limit = limit
                .flatten()
                .filter(|octets| !is_negative(octets) && octets.iter().any(|octet| *octet != 0))
                .ok_or(ObjectError::TypeError)?;
            ElementFormat::of(&stepped(limit, Step::Down))
        }
        // The first part of a conjunction contains every value of the whole.
        "AND" => match first {
            Some(first) => return element_format(ctx, first),
            None => OCTET,
        },
        "INTEGER" => {
            let low = bound_format(ctx, first, Step::Up)?.unwrap_or(OPEN_LOW);
            let high = bound_format(ctx, arguments.get(1).copied(), Step::Down)?;
            low.or(high.unwrap_or(OPEN_HIGH))
        }
        "OR" => {
            let mut format: Option<ElementFormat> = None;
            for argument in arguments {
                let Some(next) = element_format(ctx, argument)? else {
                    return Ok(None);
                };
                format = Some(format.map_or(next, |format| format.or(next)));
            }
            format.unwrap_or(OCTET)
        }
        _ => OCTET, // check-added-lines: allow(wildcard) other types transfer octets
    }))
}
