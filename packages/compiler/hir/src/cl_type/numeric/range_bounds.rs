use super::{
    NumericBound, NumericDomain, NumericRangeError, NumericValue, double_float_from_order_key,
    double_float_order_key, ends_before, lower_bound_contains, single_float_from_order_key,
    single_float_order_key, upper_bound_contains,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct NumericRangeBounds {
    lower: Option<i128>,
    upper: Option<i128>,
    singleton: Option<NumericValue>,
}

impl NumericRangeBounds {
    pub(super) fn new(
        domain: NumericDomain,
        lower: Option<NumericBound>,
        upper: Option<NumericBound>,
    ) -> Result<Self, NumericRangeError> {
        match domain {
            NumericDomain::Integer => {
                let lower = integer_lower_endpoint(lower)?;
                let upper = integer_upper_endpoint(upper)?;
                let singleton = match (lower, upper) {
                    (Some(lower), Some(upper)) if lower == upper => {
                        i64::try_from(lower).ok().map(NumericValue::Integer)
                    }
                    (Some(_) | None, Some(_) | None) => None,
                };
                Ok(Self {
                    lower,
                    upper,
                    singleton,
                })
            }
            NumericDomain::SingleFloat => {
                let (lower, upper) = single_float_range_bounds(lower, upper)?;
                Ok(Self {
                    lower: Some(i128::from(lower)),
                    upper: Some(i128::from(upper)),
                    singleton: (lower == upper)
                        .then(|| NumericValue::SingleFloat(single_float_from_order_key(lower))),
                })
            }
            NumericDomain::DoubleFloat => {
                let (lower, upper) = double_float_range_bounds(lower, upper)?;
                Ok(Self {
                    lower: Some(i128::from(lower)),
                    upper: Some(i128::from(upper)),
                    singleton: (lower == upper)
                        .then(|| NumericValue::DoubleFloat(double_float_from_order_key(lower))),
                })
            }
        }
    }

    pub(super) const fn is_empty(self) -> bool {
        match (self.lower, self.upper) {
            (Some(lower), Some(upper)) => lower > upper,
            (None, _) | (_, None) => false,
        }
    }

    pub(super) fn contains_range(self, other: Self) -> bool {
        lower_bound_contains(self.lower, other.lower)
            && upper_bound_contains(self.upper, other.upper)
    }

    pub(super) fn is_disjoint(self, other: Self) -> bool {
        ends_before(self.upper, other.lower) || ends_before(other.upper, self.lower)
    }

    pub(super) const fn singleton(self) -> Option<NumericValue> {
        self.singleton
    }

    pub(super) fn covers_single_float_domain(self) -> bool {
        self.lower
            == Some(i128::from(single_float_order_key(
                f32::NEG_INFINITY.to_bits(),
            )))
            && self.upper == Some(i128::from(single_float_order_key(f32::INFINITY.to_bits())))
    }

    pub(super) fn covers_double_float_domain(self) -> bool {
        self.lower
            == Some(i128::from(double_float_order_key(
                f64::NEG_INFINITY.to_bits(),
            )))
            && self.upper == Some(i128::from(double_float_order_key(f64::INFINITY.to_bits())))
    }
}

fn integer_lower_endpoint(bound: Option<NumericBound>) -> Result<Option<i128>, NumericRangeError> {
    match bound {
        Some(NumericBound {
            value: NumericValue::Integer(value),
            inclusive,
        }) => Ok(Some(i128::from(value) + i128::from(!inclusive))),
        Some(bound) => Err(NumericRangeError::DomainMismatch {
            expected: NumericDomain::Integer,
            actual: bound.value.domain(),
        }),
        None => Ok(None),
    }
}

fn integer_upper_endpoint(bound: Option<NumericBound>) -> Result<Option<i128>, NumericRangeError> {
    match bound {
        Some(NumericBound {
            value: NumericValue::Integer(value),
            inclusive,
        }) => Ok(Some(i128::from(value) - i128::from(!inclusive))),
        Some(bound) => Err(NumericRangeError::DomainMismatch {
            expected: NumericDomain::Integer,
            actual: bound.value.domain(),
        }),
        None => Ok(None),
    }
}

fn single_float_range_bounds(
    lower: Option<NumericBound>,
    upper: Option<NumericBound>,
) -> Result<(u32, u32), NumericRangeError> {
    let lower = match lower {
        Some(NumericBound {
            value: NumericValue::SingleFloat(bits),
            inclusive,
        }) => {
            if NumericValue::SingleFloat(bits).is_nan() {
                return Err(NumericRangeError::NaNBoundary);
            }
            single_float_order_key(bits) + u32::from(!inclusive)
        }
        Some(bound) => {
            return Err(NumericRangeError::DomainMismatch {
                expected: NumericDomain::SingleFloat,
                actual: bound.value.domain(),
            });
        }
        None => single_float_order_key(f32::NEG_INFINITY.to_bits()),
    };
    let upper = match upper {
        Some(NumericBound {
            value: NumericValue::SingleFloat(bits),
            inclusive,
        }) => {
            if NumericValue::SingleFloat(bits).is_nan() {
                return Err(NumericRangeError::NaNBoundary);
            }
            single_float_order_key(bits) - u32::from(!inclusive)
        }
        Some(bound) => {
            return Err(NumericRangeError::DomainMismatch {
                expected: NumericDomain::SingleFloat,
                actual: bound.value.domain(),
            });
        }
        None => single_float_order_key(f32::INFINITY.to_bits()),
    };
    Ok((lower, upper))
}

fn double_float_range_bounds(
    lower: Option<NumericBound>,
    upper: Option<NumericBound>,
) -> Result<(u64, u64), NumericRangeError> {
    let lower = match lower {
        Some(NumericBound {
            value: NumericValue::DoubleFloat(bits),
            inclusive,
        }) => {
            if NumericValue::DoubleFloat(bits).is_nan() {
                return Err(NumericRangeError::NaNBoundary);
            }
            double_float_order_key(bits) + u64::from(!inclusive)
        }
        Some(bound) => {
            return Err(NumericRangeError::DomainMismatch {
                expected: NumericDomain::DoubleFloat,
                actual: bound.value.domain(),
            });
        }
        None => double_float_order_key(f64::NEG_INFINITY.to_bits()),
    };
    let upper = match upper {
        Some(NumericBound {
            value: NumericValue::DoubleFloat(bits),
            inclusive,
        }) => {
            if NumericValue::DoubleFloat(bits).is_nan() {
                return Err(NumericRangeError::NaNBoundary);
            }
            double_float_order_key(bits) - u64::from(!inclusive)
        }
        Some(bound) => {
            return Err(NumericRangeError::DomainMismatch {
                expected: NumericDomain::DoubleFloat,
                actual: bound.value.domain(),
            });
        }
        None => double_float_order_key(f64::INFINITY.to_bits()),
    };
    Ok((lower, upper))
}
