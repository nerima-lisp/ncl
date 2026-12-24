//! Random-state objects and Common Lisp numeric constants.

use core::cell::Cell;
use ncl_object::typed::ConditionErrorData;
use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, Handle, LambdaList, LispError, Local, MultipleValues, ObjectError, ObjectRef,
    Package, Parameter, ParameterType, Runtime, Scope, ThreadContext, Word, classify_object,
    instance_class, make_double, make_instance, set_symbol_constant, set_symbol_special,
    set_symbol_value, slot_ref, slot_set,
};
use ncl_sys::RootSlot;

use crate::arithmetic::{Integer, arbitrary_integer, arbitrary_integer_word, type_error};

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

use crate::MOST_POSITIVE_FIXNUM;

fn u64_to_f64(value: u64) -> Result<f64, ObjectError> {
    let high = u32::try_from(value >> 32).map_err(|_| ObjectError::Layout)?;
    let low = u32::try_from(value & u64::from(u32::MAX)).map_err(|_| ObjectError::Layout)?;
    Ok(f64::from(high) * 4_294_967_296.0 + f64::from(low))
}

const STATE_SLOT: usize = 0;
const INITIAL_SEED: i64 = 0x0135_79bd_f246_8acd;
const ANY: Parameter = Parameter {
    name: BuiltinName::new("OBJECT"),
    ty: ParameterType::Any,
};
const RANDOM_REQUIRED: &[Parameter] = &[Parameter {
    name: BuiltinName::new("LIMIT"),
    ty: ParameterType::Number,
}];

fn random_state_class(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    if let Some(class) = runtime.class(ctx, "RANDOM-STATE") {
        return Ok(class);
    }
    runtime.define_class(ctx, "RANDOM-STATE", Word::fixnum(1))?;
    runtime
        .class(ctx, "RANDOM-STATE")
        .ok_or(ObjectError::Layout)
}

fn state_p(ctx: &mut ThreadContext, runtime: &Runtime, value: Word) -> Result<bool, ObjectError> {
    let ObjectRef::Instance(_) = classify_object(ctx, value) else {
        return Ok(false);
    };
    Ok(instance_class(ctx, ncl_object::Instance::from_word(value))?
        == runtime
            .class(ctx, "RANDOM-STATE")
            .ok_or(ObjectError::Layout)?)
}

fn make_state(ctx: &mut ThreadContext, runtime: &Runtime, seed: i64) -> Result<Word, ObjectError> {
    let mut class = random_state_class(ctx, runtime)?;
    with_root(ctx, &mut class, |ctx, class| {
        Ok(make_instance(
            ctx,
            runtime,
            *class,
            &[Word::fixnum(seed & MOST_POSITIVE_FIXNUM)],
        )?
        .into())
    })
}

fn next_word(ctx: &mut ThreadContext, state: Word) -> Result<u64, ObjectError> {
    let instance = ncl_object::Instance::from_word(state);
    let mut seed = slot_ref(ctx, instance, STATE_SLOT)?
        .as_fixnum()
        .ok_or(ObjectError::TypeError)
        .and_then(|seed| u64::try_from(seed).map_err(|_| ObjectError::TypeError))?;
    seed ^= seed << 13;
    seed ^= seed >> 17;
    seed ^= seed << 5;
    let mask = u64::try_from(MOST_POSITIVE_FIXNUM).map_err(|_| ObjectError::TypeError)?;
    let next = i64::try_from(seed & mask).map_err(|_| ObjectError::TypeError)?;
    slot_set(ctx, instance, STATE_SLOT, Word::fixnum(next))?;
    u64::try_from(next).map_err(|_| ObjectError::TypeError)
}

fn random_bits(ctx: &mut ThreadContext, state: Word, bits: u64) -> Result<Integer, ObjectError> {
    let word_bits = u64::from(MOST_POSITIVE_FIXNUM.count_ones());
    let mut value = Integer::ZERO;
    let mut offset = 0_u64;
    while offset < bits {
        let taken = word_bits.min(bits - offset);
        let word = next_word(ctx, state)? & ((1_u64 << taken) - 1);
        value = Integer::from_i128(i128::from(word))
            .ash(i128::from(offset))
            .and_then(|word| value.add(&word))
            .ok_or(ObjectError::Layout)?;
        offset += taken;
    }
    Ok(value)
}

fn bit_length(value: Integer) -> Result<u64, ObjectError> {
    let (_, limbs) = value.into_limbs_and_sign();
    let Some(top) = limbs.last() else {
        return Ok(0);
    };
    let length = u64::try_from(limbs.len()).map_err(|_| ObjectError::Layout)?;
    Ok(length * u64::from(u32::BITS) - u64::from(top.leading_zeros()))
}

/// Draw from `0..bound` by rejection; `bound` must be positive.
fn random_below(
    ctx: &mut ThreadContext,
    state: Word,
    bound: &Integer,
) -> Result<Integer, ObjectError> {
    let bits = bit_length(
        bound
            .sub(&Integer::from_i128(1))
            .ok_or(ObjectError::Layout)?,
    )?;
    loop {
        let value = random_bits(ctx, state, bits)?;
        if value.cmp(bound).is_lt() {
            return Ok(value);
        }
    }
}

/// Build `(OR (INTEGER 1) (FLOAT (0)))`, the type of the limits `RANDOM` accepts.
fn limit_type<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<Handle<'ctx>, ObjectError> {
    let nil = scope.root(Local::from_word(Word::NIL));
    let zero = scope.root(Local::from_word(Word::fixnum(0)));
    let one = scope.root(Local::from_word(Word::fixnum(1)));
    let exclusive_zero = scope.make_cons(runtime, zero, nil)?;
    let ranges = [("FLOAT", exclusive_zero), ("INTEGER", one)];
    let mut alternatives = nil;
    for (name, bound) in ranges {
        let name = scope.intern(runtime, "COMMON-LISP", name)?;
        let range = scope.make_cons(runtime, bound, nil)?;
        let range = scope.make_cons(runtime, name, range)?;
        alternatives = scope.make_cons(runtime, range, alternatives)?;
    }
    let or = scope.intern(runtime, "COMMON-LISP", "OR")?;
    scope.make_cons(runtime, or, alternatives)
}

/// Signal a type error for a limit that is neither a positive integer nor a positive float.
fn limit_error(ctx: &mut ThreadContext, runtime: &Runtime, limit: Word) -> ObjectError {
    let mut scope = Scope::new(ctx);
    let limit: Handle<'_> = scope.root(Local::from_word(limit));
    match limit_type(&mut scope, runtime) {
        Ok(expected) => {
            let datum = scope.get(limit).as_word();
            let expected_type = scope.get(expected).as_word();
            scope
                .context_mut()
                .set_pending_lisp_error(LispError::Condition(ConditionErrorData::TypeError {
                    datum,
                    expected_type,
                }));
            ObjectError::TypeError
        }
        Err(error) => error,
    }
}

fn random_integer(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    state: Word,
    limit: Word,
) -> Result<Word, ObjectError> {
    let bound = arbitrary_integer(ctx, limit)?;
    if bound.is_negative() || bound.is_zero() {
        return Err(limit_error(ctx, runtime, limit));
    }
    let value = random_below(ctx, state, &bound)?;
    arbitrary_integer_word(ctx, runtime, value)
}

fn random_float(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    state: Word,
    bound: f64,
) -> Result<Word, ObjectError> {
    let modulus = u64::try_from(MOST_POSITIVE_FIXNUM)
        .ok()
        .and_then(|value| value.checked_add(1))
        .ok_or(ObjectError::TypeError)?;
    let fraction = u64_to_f64(next_word(ctx, state)?)? / u64_to_f64(modulus)?;
    make_double(ctx, runtime, bound * fraction).map(Into::into)
}

fn random_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let limit = args.required(0)?;
    let state = args.get(1).map_or_else(
        || -> Result<Word, ObjectError> {
            let package = runtime
                .find_package(ctx, "COMMON-LISP")
                .ok_or(ObjectError::PackageConflict)?;
            let (symbol, _) = Package::from_word(package).intern(ctx, runtime, "*RANDOM-STATE*")?;
            ncl_object::symbol_value(ctx, symbol)
        },
        Ok,
    )?;
    if !state_p(ctx, runtime, state)? {
        return Err(type_error(ctx, runtime, state, "RANDOM-STATE"));
    }
    let mut rooted_state = state;
    let token = ncl_object::push_root(ctx, &mut rooted_state);
    let result = match classify_object(ctx, limit) {
        ObjectRef::DoubleFloat(value) => {
            let bound = ncl_object::double_value(ctx, ncl_object::DoubleFloat::from_word(value))?;
            if bound.is_finite() && bound > 0.0 {
                random_float(ctx, runtime, rooted_state, bound)
            } else {
                Err(limit_error(ctx, runtime, limit))
            }
        }
        ObjectRef::Fixnum(_) | ObjectRef::Bignum(_) => {
            random_integer(ctx, runtime, rooted_state, limit)
        }
        // check-added-lines: allow(wildcard) every other object is outside the limit type
        _ => Err(limit_error(ctx, runtime, limit)),
    };
    if !ncl_object::pop_root(ctx, token) {
        return Err(ObjectError::Layout);
    }
    result
}

fn make_random_state_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    match args.get(0) {
        None | Some(Word::NIL) => make_state(ctx, runtime, INITIAL_SEED),
        Some(Word::TRUE) => make_state(ctx, runtime, INITIAL_SEED ^ 0x5dee_ce66),
        Some(value) if state_p(ctx, runtime, value)? => {
            let seed = slot_ref(ctx, ncl_object::Instance::from_word(value), STATE_SLOT)?
                .as_fixnum()
                .ok_or(ObjectError::TypeError)?;
            make_state(ctx, runtime, seed)
        }
        Some(value) => Err(type_error(ctx, runtime, value, "RANDOM-STATE")),
    }
}

fn random_state_p_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(if state_p(ctx, runtime, args.required(0)?)? {
        Word::TRUE
    } else {
        Word::NIL
    })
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

fn register_constants(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let mut package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    with_root(ctx, &mut package, |ctx, package| {
        set_constant(
            ctx,
            runtime,
            *package,
            "MOST-POSITIVE-FIXNUM",
            Word::fixnum(crate::MOST_POSITIVE_FIXNUM),
        )?;
        set_constant(
            ctx,
            runtime,
            *package,
            "MOST-NEGATIVE-FIXNUM",
            Word::fixnum(crate::MOST_NEGATIVE_FIXNUM),
        )?;
        set_float_constant(ctx, runtime, *package, "PI", std::f64::consts::PI)?;
        for name in [
            "SHORT-FLOAT-EPSILON",
            "SINGLE-FLOAT-EPSILON",
            "DOUBLE-FLOAT-EPSILON",
            "LONG-FLOAT-EPSILON",
        ] {
            set_float_constant(ctx, runtime, *package, name, f64::EPSILON)?;
        }
        for name in [
            "SHORT-FLOAT-NEGATIVE-EPSILON",
            "SINGLE-FLOAT-NEGATIVE-EPSILON",
            "DOUBLE-FLOAT-NEGATIVE-EPSILON",
            "LONG-FLOAT-NEGATIVE-EPSILON",
        ] {
            set_float_constant(ctx, runtime, *package, name, f64::EPSILON / 2.0)?;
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

/// Register random-state support and numeric constants.
pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    register_constants(ctx, runtime)?;
    let mut package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    with_root(ctx, &mut package, |ctx, package| {
        let (mut symbol, _) =
            Package::from_word(*package).intern(ctx, runtime, "*RANDOM-STATE*")?;
        with_root(ctx, &mut symbol, |ctx, symbol| {
            set_symbol_special(ctx, *symbol, true)?;
            let mut state = make_state(ctx, runtime, INITIAL_SEED)?;
            with_root(ctx, &mut state, |ctx, state| {
                set_symbol_value(ctx, *symbol, *state)
            })
        })
    })?;

    let descriptor = Builtin {
        lambda_list: LambdaList::with_optional(RANDOM_REQUIRED, &[ANY]),
        convention: BuiltinConvention::Adapted,
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("RANDOM")),
        BuiltinImplementation::direct(descriptor, random_builtin),
    )?;
    let descriptor = Builtin {
        lambda_list: LambdaList::with_optional(&[], &[ANY]),
        convention: BuiltinConvention::Adapted,
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("MAKE-RANDOM-STATE"),
        ),
        BuiltinImplementation::direct(descriptor, make_random_state_builtin),
    )?;
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(&[ANY]),
        convention: BuiltinConvention::Direct(ncl_object::Arity::exact(1)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("RANDOM-STATE-P"),
        ),
        BuiltinImplementation::direct(descriptor, random_state_p_builtin),
    )?;
    Ok(())
}
