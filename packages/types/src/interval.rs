//! Finite unions of intervals on the real line.

use std::cmp::Ordering;

/// An exact interval endpoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Int(i128),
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

impl Num {
    fn is_integral(self) -> bool {
        match self {
            Self::Int(_) => true,
            Self::Float(float) => float.fract() == 0.0,
        }
    }

    pub fn compare(self, other: Self) -> Ordering {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a.cmp(&b),
            (Self::Int(a), Self::Float(b)) => compare_int_float(a, b),
            (Self::Float(a), Self::Int(b)) => compare_int_float(b, a).reverse(),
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
