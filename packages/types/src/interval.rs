//! Finite unions of intervals on the real line.

use std::cmp::Ordering;

/// An exact interval endpoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i128),
    /// A rational that is not an integer; [`Num::ratio`] makes it.
    Ratio {
        numerator: i64,
        denominator: i64,
    },
    Float(f64),
}

/// Compare an integer with a finite or infinite double without rounding.
fn compare_int_float(int: i128, float: f64) -> Ordering {
    let nearest = format!("{int}").parse::<f64>().unwrap_or(f64::INFINITY);
    match nearest.partial_cmp(&float) {
        Some(Ordering::Equal) | None => format!("{float:.0}")
            .parse::<i128>()
            .map_or(Ordering::Equal, |exact| int.cmp(&exact)),
        Some(order) => order,
    }
}

/// Compare a non-integer ratio with an integer: it lies strictly between its
/// floor and the integer above.
fn compare_ratio_int(numerator: i64, denominator: i64, int: i128) -> Ordering {
    if int <= i128::from(numerator.div_euclid(denominator)) {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

/// Compare a ratio with a double without rounding: both are scaled by the
/// power of two that makes the double an integer. A product that saturates
/// has outgrown the other side, which stays below 2^116.
fn compare_ratio_float(numerator: i64, denominator: i64, float: f64) -> Ordering {
    if !float.is_finite() {
        return 0.0_f64.partial_cmp(&float).unwrap_or(Ordering::Equal);
    }
    const FRACTION_BITS: u32 = 52;
    let bits = float.to_bits();
    let fraction = bits & ((1 << FRACTION_BITS) - 1);
    let biased = (bits >> FRACTION_BITS) & 0x7FF;
    let magnitude = i128::from(if biased == 0 {
        fraction
    } else {
        fraction | (1 << FRACTION_BITS)
    });
    let significand = if float.is_sign_negative() {
        -magnitude
    } else {
        magnitude
    };
    // `float` is `significand * 2^(exponent - 1075)`.
    let exponent = biased.max(1);
    let scaled = |value: i128, shift: u64| {
        value.saturating_mul(2_i128.saturating_pow(u32::try_from(shift).unwrap_or(u32::MAX)))
    };
    scaled(i128::from(numerator), 1075_u64.saturating_sub(exponent)).cmp(&scaled(
        significand * i128::from(denominator),
        exponent.saturating_sub(1075),
    ))
}

impl Num {
    /// The quotient of two integers, or `None` unless the denominator is
    /// positive.
    pub fn ratio(numerator: i64, denominator: i64) -> Option<Self> {
        if denominator <= 0 {
            return None;
        }
        Some(if numerator % denominator == 0 {
            Self::Int(i128::from(numerator / denominator))
        } else {
            Self::Ratio {
                numerator,
                denominator,
            }
        })
    }

    fn is_integral(self) -> bool {
        match self {
            Self::Int(_) => true,
            Self::Ratio { .. } => false,
            Self::Float(float) => float.fract() == 0.0,
        }
    }

    pub fn compare(self, other: Self) -> Ordering {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a.cmp(&b),
            (Self::Int(a), Self::Float(b)) => compare_int_float(a, b),
            (Self::Float(a), Self::Int(b)) => compare_int_float(b, a).reverse(),
            (
                Self::Ratio {
                    numerator,
                    denominator,
                },
                Self::Int(int),
            ) => compare_ratio_int(numerator, denominator, int),
            (
                Self::Ratio {
                    numerator,
                    denominator,
                },
                Self::Float(float),
            ) => compare_ratio_float(numerator, denominator, float),
            (
                Self::Ratio {
                    numerator: a,
                    denominator: b,
                },
                Self::Ratio {
                    numerator: c,
                    denominator: d,
                },
            ) => (i128::from(a) * i128::from(d)).cmp(&(i128::from(c) * i128::from(b))),
            (Self::Int(_) | Self::Float(_), Self::Ratio { .. }) => other.compare(self).reverse(),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
        }
    }
}

/// One end of an interval; `None` is unbounded.
pub type Bound = Option<(Num, Openness)>;

/// Whether an endpoint belongs to its interval.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Openness {
    Open,
    Closed,
}

/// Which numbers exist between two endpoints.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Domain {
    /// Integers and character codes.
    Discrete,
    /// Non-integer rationals: dense, but never equal to an integer.
    Ratio,
    /// Floating-point values.
    Dense,
}

/// A sorted union of disjoint intervals.
#[derive(Clone, Debug, PartialEq)]
pub struct Intervals {
    domain: Domain,
    parts: Vec<(Bound, Bound)>,
}

/// Turn an integer-domain endpoint into a closed integer one, or `None` when
/// no integer lies on the inner side of it.
fn closed_integer(bound: Bound, lower: bool) -> Option<Bound> {
    let Some((num, openness)) = bound else {
        return Some(None);
    };
    let step = if lower { 1 } else { -1 };
    let value = match num {
        Num::Int(value) if openness == Openness::Open => value.saturating_add(step),
        Num::Int(value) => value,
        Num::Ratio {
            numerator,
            denominator,
        } => i128::from(numerator.div_euclid(denominator)) + i128::from(lower),
        Num::Float(float) => {
            let rounded = if lower { float.ceil() } else { float.floor() };
            let Ok(value) = format!("{rounded:.0}").parse::<i128>() else {
                if rounded.is_infinite() {
                    // No integer is beyond an infinity, and every one is
                    // within the opposite one.
                    let excludes = lower == (rounded > 0.0);
                    return (!excludes).then_some(None);
                }
                // Every double this large is an integer and bignums reach
                // past it, so it stays as the endpoint. NaN orders nothing.
                return Some((!rounded.is_nan()).then_some((Num::Float(rounded), openness)));
            };
            let exact = rounded.total_cmp(&float) == Ordering::Equal;
            if openness == Openness::Open && exact {
                value.saturating_add(step)
            } else {
                value
            }
        }
    };
    Some(Some((Num::Int(value), Openness::Closed)))
}

/// The double next to `float`.
const fn neighbor(float: f64, above: bool) -> f64 {
    if above {
        float.next_up()
    } else {
        float.next_down()
    }
}

/// The double nearest to `num` on the inner side of it. `guess` is a few doubles
/// away at most, because it only rounds the parts of `num`.
fn inner_double(num: Num, guess: f64, lower: bool) -> f64 {
    let outside = if lower {
        Ordering::Less
    } else {
        Ordering::Greater
    };
    let mut inner = guess;
    while Num::Float(inner).compare(num) == outside {
        inner = neighbor(inner, lower);
    }
    while Num::Float(neighbor(inner, !lower)).compare(num) != outside {
        inner = neighbor(inner, !lower);
    }
    inner
}

/// Turn a float-domain endpoint into a closed double, or `None` when no double
/// lies on the inner side of it. Doubles are discrete, so ranges that meet at
/// one endpoint leave no gap between them.
fn closed_double(bound: Bound, lower: bool) -> Option<Bound> {
    let Some((num, openness)) = bound else {
        return Some(None);
    };
    let nearest = |integer: i128| format!("{integer}").parse::<f64>().unwrap_or(f64::NAN);
    let inner = match num {
        Num::Float(float) => float,
        Num::Int(value) => inner_double(num, nearest(value), lower),
        Num::Ratio {
            numerator,
            denominator,
        } => {
            let guess = nearest(i128::from(numerator)) / nearest(i128::from(denominator));
            inner_double(num, guess, lower)
        }
    };
    let excluded = openness == Openness::Open && Num::Float(inner).compare(num) == Ordering::Equal;
    if !excluded {
        return Some(Some((Num::Float(inner), Openness::Closed)));
    }
    if inner.is_nan() {
        // NaN orders nothing, so it has no neighbor to move to.
        return Some(bound);
    }
    let next = neighbor(inner, lower);
    // Nothing lies beyond an infinity.
    (next != inner).then_some(Some((Num::Float(next), Openness::Closed)))
}

/// The tighter of two endpoints on the same side.
fn tighter(a: Bound, b: Bound, lower: bool) -> Bound {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some((x, x_open)), Some((y, y_open))) => Some(match x.compare(y) {
            Ordering::Equal => {
                if x_open == Openness::Open {
                    (x, x_open)
                } else {
                    (y, y_open)
                }
            }
            order if (order == Ordering::Greater) == lower => (x, x_open),
            Ordering::Less | Ordering::Greater => (y, y_open),
        }),
    }
}

fn flipped(bound: Bound) -> Bound {
    bound.map(|(num, openness)| {
        let openness = match openness {
            Openness::Open => Openness::Closed,
            Openness::Closed => Openness::Open,
        };
        (num, openness)
    })
}

impl Intervals {
    pub const fn empty(domain: Domain) -> Self {
        Self {
            domain,
            parts: Vec::new(),
        }
    }

    pub fn full(domain: Domain) -> Self {
        Self {
            domain,
            parts: vec![(None, None)],
        }
    }

    pub fn range(domain: Domain, low: Bound, high: Bound) -> Self {
        let mut result = Self::empty(domain);
        result.push(low, high);
        result
    }

    fn push(&mut self, mut low: Bound, mut high: Bound) {
        if self.domain == Domain::Discrete {
            let (Some(closed_low), Some(closed_high)) =
                (closed_integer(low, true), closed_integer(high, false))
            else {
                return;
            };
            (low, high) = (closed_low, closed_high);
        }
        if self.domain == Domain::Dense {
            let (Some(closed_low), Some(closed_high)) =
                (closed_double(low, true), closed_double(high, false))
            else {
                return;
            };
            (low, high) = (closed_low, closed_high);
        }
        if let (Some((a, a_open)), Some((b, b_open))) = (low, high) {
            match a.compare(b) {
                Ordering::Greater => return,
                Ordering::Equal => {
                    let open = a_open == Openness::Open || b_open == Openness::Open;
                    if open || (self.domain == Domain::Ratio && a.is_integral()) {
                        return;
                    }
                }
                Ordering::Less => {}
            }
        }
        self.parts.push((low, high));
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn intersect(&self, other: &Self) -> Self {
        let mut result = Self::empty(self.domain);
        for &(low, high) in &self.parts {
            for &(other_low, other_high) in &other.parts {
                result.push(
                    tighter(low, other_low, true),
                    tighter(high, other_high, false),
                );
            }
        }
        result
    }

    pub fn complement(&self) -> Self {
        let mut result = Self::full(self.domain);
        for &(low, high) in &self.parts {
            let mut outside = Self::empty(self.domain);
            if low.is_some() {
                outside.push(None, flipped(low));
            }
            if high.is_some() {
                outside.push(flipped(high), None);
            }
            result = result.intersect(&outside);
        }
        result
    }

    pub fn union(&self, other: &Self) -> Self {
        self.complement()
            .intersect(&other.complement())
            .complement()
    }
}
