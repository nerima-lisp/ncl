//! ANSI Common Lisp numeric builtins.

mod arithmetic;
mod bitops;
mod complex;
mod constants;
/// Typed failures from numeric operations.
pub mod error;
mod random;
mod rational_float;
mod remainder;
mod rounding;
mod transcendental;

pub use arithmetic::{eql_words, real_words_equal};
pub use error::NumberError;

use core::cell::Cell;
use ncl_object::{
    Arity, Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, ObjectError, Package, Parameter, ParameterType, Runtime,
    RustBuiltin, ThreadContext, Word, set_symbol_constant, set_symbol_special, set_symbol_value,
};
use ncl_sys::RootSlot;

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

pub(crate) const MOST_POSITIVE_FIXNUM: i64 = i64::MAX >> ncl_sys::FIXNUM_TAG_BITS;

fn install(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &'static str,
    arity: u8,
    direct: bool,
    callback: RustBuiltin,
) -> Result<(), ObjectError> {
    const NO_PARAMETERS: &[Parameter] = &[];
    const ONE_PARAMETER: &[Parameter] = &[Parameter {
        name: BuiltinName::new("NUMBER"),
        ty: ParameterType::Number,
    }];
    const TWO_PARAMETERS: &[Parameter] = &[
        Parameter {
            name: BuiltinName::new("NUMBER"),
            ty: ParameterType::Number,
        },
        Parameter {
            name: BuiltinName::new("DIVISOR"),
            ty: ParameterType::Number,
        },
    ];
    const THREE_PARAMETERS: &[Parameter] = &[
        Parameter {
            name: BuiltinName::new("NUMBER"),
            ty: ParameterType::Number,
        },
        Parameter {
            name: BuiltinName::new("NUMBER"),
            ty: ParameterType::Number,
        },
        Parameter {
            name: BuiltinName::new("NUMBER"),
            ty: ParameterType::Number,
        },
    ];
    let descriptor = if direct {
        Builtin {
            lambda_list: LambdaList::fixed(match arity {
                0 => NO_PARAMETERS,
                1 => ONE_PARAMETER,
                2 => TWO_PARAMETERS,
                3 => THREE_PARAMETERS,
                _ => return Err(ObjectError::TypeError),
            }),
            convention: BuiltinConvention::Direct(Arity::exact(arity)),
        }
    } else {
        let required: &'static [Parameter] = if arity == 0 { &[] } else { ONE_PARAMETER };
        Builtin {
            lambda_list: LambdaList::with_rest(
                required,
                Parameter {
                    name: BuiltinName::new("NUMBER"),
                    ty: ParameterType::Number,
                },
            ),
            convention: BuiltinConvention::Adapted,
        }
    };
    let identifier = BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    let implementation = BuiltinImplementation::direct(descriptor, callback);
    runtime
        .register_builtin(ctx, identifier, implementation)
        .map(|_| ())
}

fn install_set(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    entries: &[(&'static str, u8, bool, RustBuiltin)],
) -> Result<(), ObjectError> {
    for &(name, arity, direct, callback) in entries {
        install(runtime, ctx, name, arity, direct, callback)?;
    }
    Ok(())
}

fn install_optional_set(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    entries: &[(&'static str, RustBuiltin)],
) -> Result<(), ObjectError> {
    const REQUIRED: &[Parameter] = &[Parameter {
        name: BuiltinName::new("NUMBER"),
        ty: ParameterType::Number,
    }];
    const OPTIONAL: &[Parameter] = &[Parameter {
        name: BuiltinName::new("DIVISOR"),
        ty: ParameterType::Number,
    }];
    for &(name, callback) in entries {
        let descriptor = Builtin {
            lambda_list: LambdaList::with_optional(REQUIRED, OPTIONAL),
            convention: BuiltinConvention::Adapted,
        };
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::direct(descriptor, callback),
        )?;
    }
    Ok(())
}

fn install_rational_float(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    const ONE: &[Parameter] = &[Parameter {
        name: BuiltinName::new("NUMBER"),
        ty: ParameterType::Number,
    }];
    const TWO_FLOATS: &[Parameter] = &[
        Parameter {
            name: BuiltinName::new("FLOAT"),
            ty: ParameterType::Number,
        },
        Parameter {
            name: BuiltinName::new("SCALE"),
            ty: ParameterType::Number,
        },
    ];
    const NUMBER_AND_TOLERANCE: &[Parameter] = &[
        Parameter {
            name: BuiltinName::new("NUMBER"),
            ty: ParameterType::Number,
        },
        Parameter {
            name: BuiltinName::new("TOLERANCE"),
            ty: ParameterType::Number,
        },
    ];
    for (name, callback) in [
        ("NUMERATOR", rational_float::numerator as RustBuiltin),
        ("DENOMINATOR", rational_float::denominator as RustBuiltin),
        ("RATIONAL", rational_float::rational as RustBuiltin),
        // Both functions are exact, which CLHS permits for `RATIONALIZE`.
        ("RATIONALIZE", rational_float::rational as RustBuiltin),
        ("DECODE-FLOAT", rational_float::decode_float as RustBuiltin),
        (
            "INTEGER-DECODE-FLOAT",
            rational_float::integer_decode_float as RustBuiltin,
        ),
        ("FLOAT-DIGITS", rational_float::float_digits as RustBuiltin),
        (
            "FLOAT-PRECISION",
            rational_float::float_precision as RustBuiltin,
        ),
        ("FLOAT-RADIX", rational_float::float_radix as RustBuiltin),
    ] {
        let descriptor = Builtin {
            lambda_list: LambdaList::fixed(ONE),
            convention: BuiltinConvention::Direct(Arity::exact(1)),
        };
        runtime.register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            BuiltinImplementation::direct(descriptor, callback),
        )?;
    }
    let scale = Builtin {
        lambda_list: LambdaList::fixed(TWO_FLOATS),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("SCALE-FLOAT")),
        BuiltinImplementation::direct(scale, rational_float::scale_float),
    )?;
    let within = Builtin {
        lambda_list: LambdaList::fixed(NUMBER_AND_TOLERANCE),
        convention: BuiltinConvention::Direct(Arity::exact(2)),
    };
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::NclExt,
            BuiltinName::new("RATIONALIZE-WITHIN"),
        ),
        BuiltinImplementation::direct(within, rational_float::rationalize_within),
    )?;
    install_optional_set(
        runtime,
        ctx,
        &[
            ("FLOAT", rational_float::float),
            ("FLOAT-SIGN", rational_float::float_sign),
        ],
    )
}

/// The variables the listener sets (CLHS 25.1.1), which start as `NIL`.
const LISTENER_VARIABLES: [&str; 10] = ["*", "**", "***", "+", "++", "+++", "-", "/", "//", "///"];

/// Register numeric predicates, arithmetic, rounding, and integer operations.
///
/// # Errors
///
/// Returns an error if registration or package initialization fails.
#[expect(
    clippy::too_many_lines,
    reason = "the registration function defines the complete numeric builtin table"
)]
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    install_set(
        runtime,
        &mut ctx,
        &[
            ("NUMBERP", 1, true, arithmetic::typed_numberp),
            ("INTEGERP", 1, true, arithmetic::typed_integerp),
            ("RATIONALP", 1, true, arithmetic::typed_rationalp),
            ("FLOATP", 1, true, arithmetic::typed_floatp),
            ("REALP", 1, true, arithmetic::typed_realp),
            ("COMPLEXP", 1, true, arithmetic::typed_complexp),
            ("+", 0, false, arithmetic::typed_add),
            ("-", 1, false, arithmetic::typed_sub),
            ("*", 0, false, arithmetic::typed_mul),
            ("/", 1, false, arithmetic::typed_div),
            ("=", 1, false, arithmetic::typed_equal),
            ("EQ", 2, true, arithmetic::typed_eq),
            ("EQL", 2, true, arithmetic::typed_eql),
            ("/=", 1, false, arithmetic::typed_not_equal),
            ("<", 1, false, arithmetic::typed_less),
            (">", 1, false, arithmetic::typed_greater),
            ("<=", 1, false, arithmetic::typed_less_equal),
            (">=", 1, false, arithmetic::typed_greater_equal),
            ("MAX", 1, false, arithmetic::typed_max),
            ("MIN", 1, false, arithmetic::typed_min),
            ("1+", 1, true, arithmetic::typed_one_plus),
            ("1-", 1, true, arithmetic::typed_one_minus),
            ("ABS", 1, true, arithmetic::typed_abs),
            ("SIGNUM", 1, true, arithmetic::typed_signum),
            ("ZEROP", 1, true, arithmetic::typed_zerop),
            ("PLUSP", 1, true, arithmetic::typed_plusp),
            ("MINUSP", 1, true, arithmetic::typed_minusp),
            ("EVENP", 1, true, arithmetic::typed_evenp),
            ("ODDP", 1, true, arithmetic::typed_oddp),
            ("MOD", 2, true, remainder::typed_mod),
            ("REM", 2, true, remainder::typed_rem),
            ("GCD", 0, false, remainder::typed_gcd),
            ("LCM", 0, false, remainder::typed_lcm),
            ("ISQRT", 1, true, remainder::typed_isqrt),
            ("EXP", 1, true, arithmetic::typed_exp),
            ("EXPT", 2, true, arithmetic::typed_expt),
            ("SQRT", 1, true, transcendental::typed_sqrt),
            ("SIN", 1, true, transcendental::typed_sin),
            ("COS", 1, true, transcendental::typed_cos),
            ("TAN", 1, true, transcendental::typed_tan),
            ("ASIN", 1, true, transcendental::typed_asin),
            ("ACOS", 1, true, transcendental::typed_acos),
            ("SINH", 1, true, transcendental::typed_sinh),
            ("COSH", 1, true, transcendental::typed_cosh),
            ("TANH", 1, true, transcendental::typed_tanh),
            ("ASINH", 1, true, transcendental::typed_asinh),
            ("ACOSH", 1, true, transcendental::typed_acosh),
            ("ATANH", 1, true, transcendental::typed_atanh),
            ("CONJUGATE", 1, true, complex::typed_conjugate),
            ("CIS", 1, true, complex::typed_cis),
            ("PHASE", 1, true, complex::typed_phase),
            ("REALPART", 1, true, complex::typed_realpart),
            ("IMAGPART", 1, true, complex::typed_imagpart),
        ],
    )?;
    install_rational_float(runtime, &mut ctx)?;
    install_optional_set(
        runtime,
        &mut ctx,
        &[
            ("LOG", transcendental::typed_log),
            ("ATAN", transcendental::typed_atan),
            ("COMPLEX", complex::typed_complex),
        ],
    )?;
    install_optional_set(
        runtime,
        &mut ctx,
        &[
            ("FLOOR", rounding::typed_floor),
            ("CEILING", rounding::typed_ceiling),
            ("TRUNCATE", rounding::typed_truncate),
            ("ROUND", rounding::typed_round),
            ("FFLOOR", rounding::typed_ffloor),
            ("FCEILING", rounding::typed_fceiling),
            ("FTRUNCATE", rounding::typed_ftruncate),
            ("FROUND", rounding::typed_fround),
        ],
    )?;
    install_set(
        runtime,
        &mut ctx,
        &[
            ("LOGAND", 0, false, bitops::typed_logand),
            ("LOGIOR", 0, false, bitops::typed_logior),
            ("LOGXOR", 0, false, bitops::typed_logxor),
            ("LOGNOT", 1, true, bitops::typed_lognot),
            ("LOGEQV", 0, false, bitops::typed_logeqv),
            ("LOGNAND", 2, true, bitops::typed_lognand),
            ("LOGNOR", 2, true, bitops::typed_lognor),
            ("LOGANDC1", 2, true, bitops::typed_logandc1),
            ("LOGANDC2", 2, true, bitops::typed_logandc2),
            ("LOGORC1", 2, true, bitops::typed_logorc1),
            ("LOGORC2", 2, true, bitops::typed_logorc2),
            ("LOGTEST", 2, true, bitops::typed_logtest),
            ("LOGBITP", 2, true, bitops::typed_logbitp),
            ("LOGCOUNT", 1, true, bitops::typed_logcount),
            ("INTEGER-LENGTH", 1, true, bitops::typed_integer_length),
            ("ASH", 2, true, bitops::typed_ash),
            ("BYTE", 2, true, bitops::typed_byte),
            ("BYTE-SIZE", 1, true, bitops::typed_byte_size),
            ("BYTE-POSITION", 1, true, bitops::typed_byte_position),
            ("LDB", 2, true, bitops::typed_ldb),
            ("DPB", 3, true, bitops::typed_dpb),
            ("LDB-TEST", 2, true, bitops::typed_ldb_test),
            ("MASK-FIELD", 2, true, bitops::typed_mask_field),
            ("DEPOSIT-FIELD", 3, true, bitops::typed_deposit_field),
            ("BOOLE", 3, true, bitops::typed_boole),
        ],
    )?;
    constants::register(&mut ctx, runtime)?;
    random::register(&mut ctx, runtime)?;
    let mut package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    with_root(&mut ctx, &mut package, |ctx, package| {
        for name in LISTENER_VARIABLES {
            let (symbol, _) = Package::from_word(*package).intern(ctx, runtime, name)?;
            set_symbol_special(ctx, symbol, true)?;
            set_symbol_value(ctx, symbol, Word::NIL)?;
        }
        for (name, value) in [
            ("BOOLE-CLR", bitops::BOOLE_CLR),
            ("BOOLE-1", bitops::BOOLE_1),
            ("BOOLE-2", bitops::BOOLE_2),
            ("BOOLE-C1", bitops::BOOLE_C1),
            ("BOOLE-C2", bitops::BOOLE_C2),
            ("BOOLE-AND", bitops::BOOLE_AND),
            ("BOOLE-IOR", bitops::BOOLE_IOR),
            ("BOOLE-XOR", bitops::BOOLE_XOR),
            ("BOOLE-EQV", bitops::BOOLE_EQV),
            ("BOOLE-NAND", bitops::BOOLE_NAND),
            ("BOOLE-NOR", bitops::BOOLE_NOR),
            ("BOOLE-ANDC1", bitops::BOOLE_ANDC1),
            ("BOOLE-ANDC2", bitops::BOOLE_ANDC2),
            ("BOOLE-ORC1", bitops::BOOLE_ORC1),
            ("BOOLE-ORC2", bitops::BOOLE_ORC2),
            ("BOOLE-SET", bitops::BOOLE_SET),
        ] {
            let (symbol, _) = Package::from_word(*package).intern(ctx, runtime, name)?;
            set_symbol_constant(ctx, symbol, true)?;
            set_symbol_value(ctx, symbol, Word::fixnum(value))?;
        }
        Ok(())
    })?;
    Ok(())
}
