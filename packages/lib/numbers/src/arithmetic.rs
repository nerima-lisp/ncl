//! Numeric builtins split by arithmetic responsibility.

use ncl_object::{
    BuiltinArgs, MultipleValues, ObjectError, ObjectRef, Runtime, ThreadContext, Word,
    classify_object,
};
use std::cmp::Ordering;

mod basic;
mod big_integer;
mod comparison;
mod core;
mod integer;
mod number;
mod predicates;

pub use basic::*;
pub use comparison::*;
use core::{add_pair, div_pair, mul_pair, sub_pair};
pub use integer::Integer;
pub use number::gcd;
#[cfg(test)]
use number::integer;
pub use number::type_error;
pub use number::{Number, exact_parts, from_parts, word};
use number::{args_numbers, bool_word, integer_value, integer_word, number, ratio};
pub use predicates::*;

pub fn arbitrary_integer(ctx: &ThreadContext, value: Word) -> Result<Integer, ObjectError> {
    integer_value(ctx, value)
}

pub fn arbitrary_integer_word(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Integer,
) -> Result<Word, ObjectError> {
    integer_word(ctx, runtime, value)
}

/// Read a real argument; complex and non-numeric objects are type errors.
pub fn real_number(ctx: &ThreadContext, value: Word) -> Result<Number, ObjectError> {
    match number(ctx, value)? {
        Number::Complex(_, _) => Err(ObjectError::TypeError),
        value => Ok(value),
    }
}

fn validate_number_arguments(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
) -> Result<(), ObjectError> {
    for &arg in args {
        // Classification only: reading the value here would copy every bignum twice.
        if !matches!(
            classify_object(ctx, arg),
            ObjectRef::Fixnum(_)
                | ObjectRef::Bignum(_)
                | ObjectRef::Ratio(_)
                | ObjectRef::DoubleFloat(_)
                | ObjectRef::Complex(_)
        ) {
            return Err(number::type_error(ctx, runtime, arg, "NUMBER"));
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Required {
    Integer,
    Real,
}

/// Name the argument behind a failed integer or real operation, so that the
/// signalled `TYPE-ERROR` carries it as its datum.
pub fn diagnose_arguments(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &[Word],
    required: Required,
    result: Result<Word, ObjectError>,
) -> Result<Word, ObjectError> {
    if !matches!(result, Err(ObjectError::TypeError)) {
        return result;
    }
    let offending = args.iter().copied().find(|&arg| {
        !match classify_object(ctx, arg) {
            ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) => true,
            ObjectRef::Ratio(_) | ObjectRef::DoubleFloat(_) => matches!(required, Required::Real),
            _ => false, // check-added-lines: allow(wildcard) every other object is non-numeric
        }
    });
    let expected = match required {
        Required::Integer => "INTEGER",
        Required::Real => "REAL",
    };
    offending.map_or(result, |datum| {
        Err(ncl_conditions::type_error(ctx, runtime, datum, expected))
    })
}

fn number_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<Number, ObjectError> {
    match number(ctx, value) {
        Ok(value) => Ok(value),
        Err(ObjectError::TypeError) => Err(number::type_error(ctx, runtime, value, "NUMBER")),
        Err(error) => Err(error),
    }
}

fn integer_argument(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<Integer, ObjectError> {
    match integer_value(ctx, value) {
        Ok(value) => Ok(value),
        Err(ObjectError::TypeError) => Err(number::type_error(ctx, runtime, value, "INTEGER")),
        Err(error) => Err(error),
    }
}

/// The exact-integer/rational `expt` fast path, shared with `transcendental`.
pub use core::integer_expt;

macro_rules! typed_runtime {
    ($name:ident, $function:ident) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            validate_number_arguments(ctx, runtime, args.as_slice())?;
            $function(ctx, runtime, args.as_slice())
        }
    };
}

macro_rules! typed_object_runtime {
    ($name:ident, $function:ident) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            $function(ctx, runtime, args.as_slice())
        }
    };
}

macro_rules! typed_predicate {
    ($name:ident, $function:ident) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            _: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            $function(ctx, runtime, args.as_slice())
        }
    };
}

typed_predicate!(typed_numberp, numberp);
typed_predicate!(typed_integerp, integerp);
typed_predicate!(typed_rationalp, rationalp);
typed_predicate!(typed_floatp, floatp);
typed_predicate!(typed_realp, realp);
typed_predicate!(typed_complexp, complexp);
typed_predicate!(typed_zerop, zerop);
typed_predicate!(typed_plusp, plusp);
typed_predicate!(typed_minusp, minusp);
typed_predicate!(typed_evenp, evenp);
typed_predicate!(typed_oddp, oddp);

typed_runtime!(typed_add, add);
typed_runtime!(typed_sub, sub);
typed_runtime!(typed_mul, mul);
typed_runtime!(typed_div, div);
typed_runtime!(typed_equal, equal);
typed_runtime!(typed_not_equal, not_equal);
typed_runtime!(typed_less, less);
typed_runtime!(typed_greater, greater);
typed_runtime!(typed_less_equal, less_equal);
typed_runtime!(typed_greater_equal, greater_equal);
typed_runtime!(typed_max, max);
typed_runtime!(typed_min, min);
typed_runtime!(typed_one_plus, one_plus);
typed_runtime!(typed_one_minus, one_minus);
typed_runtime!(typed_abs, abs);
typed_runtime!(typed_signum, signum);
typed_object_runtime!(typed_eq, eq);
typed_object_runtime!(typed_eql, eql);

#[cfg(test)]
mod tests {
    include!("arithmetic/test_cases.inc");
}
