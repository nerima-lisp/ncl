//! Common Lisp numeric constants owned by the numbers library.

use core::cell::Cell;
use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, make_double, set_symbol_constant,
    set_symbol_value,
};
use ncl_sys::RootSlot;

/// The smallest binary64 value `e` for which `1 + e` rounds away from one.
const EPSILON: f64 = f64::EPSILON / 2.0 * (1.0 + f64::EPSILON);
/// The smallest binary64 value `e` for which `1 - e` rounds away from one.
const NEGATIVE_EPSILON: f64 = f64::EPSILON / 4.0 * (1.0 + f64::EPSILON);

fn with_root<T>(
    ctx: &mut ThreadContext,
    value: &mut Word,
    f: impl FnOnce(&mut ThreadContext, RootSlot<'_>) -> Result<T, ObjectError>,
) -> Result<T, ObjectError> {
    let mut slot = Cell::new(*value);
    let token = ncl_object::push_root(ctx, slot.get_mut());
    let result = f(ctx, RootSlot::new(&slot));
    *value = slot.get();
    if !ncl_object::pop_root(ctx, token) {
        return Err(ObjectError::Layout);
    }
    result
}

fn set_constant(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    name: &'static str,
    value: Word,
) -> Result<(), ObjectError> {
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    set_symbol_constant(ctx, symbol, true)?;
    set_symbol_value(ctx, symbol, value)
}

fn set_float_constant(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    name: &'static str,
    value: f64,
) -> Result<(), ObjectError> {
    let mut value: Word = make_double(ctx, runtime, value)?.into();
    with_root(ctx, &mut value, |ctx, value| {
        set_constant(ctx, runtime, package, name, *value)
    })
}

/// Register implementation-independent numeric constants supported by NCL.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let mut package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    with_root(ctx, &mut package, |ctx, package| {
        set_constant(
            ctx,
            runtime,
            *package,
            "MOST-POSITIVE-FIXNUM",
            Word::fixnum(i64::MAX >> ncl_sys::FIXNUM_TAG_BITS),
        )?;
        set_constant(
            ctx,
            runtime,
            *package,
            "MOST-NEGATIVE-FIXNUM",
            Word::fixnum(i64::MIN >> ncl_sys::FIXNUM_TAG_BITS),
        )?;
        set_float_constant(ctx, runtime, *package, "PI", std::f64::consts::PI)?;
        for name in [
            "SHORT-FLOAT-EPSILON",
            "SINGLE-FLOAT-EPSILON",
            "DOUBLE-FLOAT-EPSILON",
            "LONG-FLOAT-EPSILON",
        ] {
            set_float_constant(ctx, runtime, *package, name, EPSILON)?;
        }
        for name in [
            "SHORT-FLOAT-NEGATIVE-EPSILON",
            "SINGLE-FLOAT-NEGATIVE-EPSILON",
            "DOUBLE-FLOAT-NEGATIVE-EPSILON",
            "LONG-FLOAT-NEGATIVE-EPSILON",
        ] {
            set_float_constant(ctx, runtime, *package, name, NEGATIVE_EPSILON)?;
        }
        for name in [
            "LEAST-POSITIVE-SHORT-FLOAT",
            "LEAST-POSITIVE-SINGLE-FLOAT",
            "LEAST-POSITIVE-DOUBLE-FLOAT",
            "LEAST-POSITIVE-LONG-FLOAT",
            "LEAST-POSITIVE-NORMALIZED-SHORT-FLOAT",
            "LEAST-POSITIVE-NORMALIZED-SINGLE-FLOAT",
            "LEAST-POSITIVE-NORMALIZED-DOUBLE-FLOAT",
            "LEAST-POSITIVE-NORMALIZED-LONG-FLOAT",
        ] {
            set_float_constant(ctx, runtime, *package, name, f64::MIN_POSITIVE)?;
        }
        for name in [
            "LEAST-NEGATIVE-SHORT-FLOAT",
            "LEAST-NEGATIVE-SINGLE-FLOAT",
            "LEAST-NEGATIVE-DOUBLE-FLOAT",
            "LEAST-NEGATIVE-LONG-FLOAT",
            "LEAST-NEGATIVE-NORMALIZED-SHORT-FLOAT",
            "LEAST-NEGATIVE-NORMALIZED-SINGLE-FLOAT",
            "LEAST-NEGATIVE-NORMALIZED-DOUBLE-FLOAT",
            "LEAST-NEGATIVE-NORMALIZED-LONG-FLOAT",
        ] {
            set_float_constant(ctx, runtime, *package, name, -f64::MIN_POSITIVE)?;
        }
        for name in [
            "MOST-POSITIVE-SHORT-FLOAT",
            "MOST-POSITIVE-SINGLE-FLOAT",
            "MOST-POSITIVE-DOUBLE-FLOAT",
            "MOST-POSITIVE-LONG-FLOAT",
        ] {
            set_float_constant(ctx, runtime, *package, name, f64::MAX)?;
        }
        for name in [
            "MOST-NEGATIVE-SHORT-FLOAT",
            "MOST-NEGATIVE-SINGLE-FLOAT",
            "MOST-NEGATIVE-DOUBLE-FLOAT",
            "MOST-NEGATIVE-LONG-FLOAT",
        ] {
            set_float_constant(ctx, runtime, *package, name, -f64::MAX)?;
        }
        Ok(())
    })
}
