//! Rust builtins for `COERCE`, `KEYWORDP`, `TYPE-OF`, and `SUBTYPEP`.
//!
//! These functions were previously declared (`define_function`) but left
//! unbound (`Word::UNBOUND`); this module gives them real implementations and
//! [`register`] binds them into the `COMMON-LISP` package.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, HeapRootedWord, MultipleValues, ObjectError, ObjectRef, Package,
    Parameter, ParameterType, Runtime, ThreadContext, Word, car, cdr, classify_object,
    simple_vector_length, simple_vector_ref,
};

use crate::{NamedType, TypeSpecifier, subtypep};

mod upgraded_complex_part_type;

const OBJECT: Parameter = Parameter {
    name: BuiltinName::new("object"),
    ty: ParameterType::Any,
};
const TWO_OBJECTS: &[Parameter] = &[OBJECT, OBJECT];

fn bool_word(value: bool) -> Word {
    if value { Word::TRUE } else { Word::NIL }
}

/// Register `COERCE`, `KEYWORDP`, `TYPE-OF`, and `SUBTYPEP` as real Rust
/// builtins, overriding the `Word::UNBOUND` placeholders installed by
/// [`crate::register::register`].
///
/// # Errors
///
/// Propagates package, intern, and registration failures.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("KEYWORDP")),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: ncl_object::LambdaList::fixed(&[OBJECT]),
                convention: BuiltinConvention::Direct(Arity::exact(1)),
            },
            keywordp_builtin,
        ),
    )?;
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("TYPE-OF")),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: ncl_object::LambdaList::fixed(&[OBJECT]),
                convention: BuiltinConvention::Direct(Arity::exact(1)),
            },
            type_of_builtin,
        ),
    )?;
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("COERCE")),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: ncl_object::LambdaList::fixed(TWO_OBJECTS),
                convention: BuiltinConvention::Direct(Arity::exact(2)),
            },
            coerce_builtin,
        ),
    )?;
    upgraded_complex_part_type::register(runtime, &mut ctx)?;
    runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("SUBTYPEP")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: ncl_object::LambdaList::with_optional(TWO_OBJECTS, &[OBJECT]),
                convention: BuiltinConvention::Adapted,
            },
            subtypep_builtin,
            |args| Ok(args.as_slice().to_vec()),
        ),
    )?;
    Ok(())
}

fn intern_common_lisp(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

fn keywordp_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = args.required(0)?;
    let result = crate::typep::is_keyword(ctx, object).map_err(|_| ObjectError::TypeError)?;
    Ok(bool_word(result))
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "Unrecognized object kinds map to the universal type T."
)]
fn type_of_name(ctx: &ThreadContext, object: Word) -> Result<&'static str, ObjectError> {
    Ok(match classify_object(ctx, object) {
        ObjectRef::Fixnum(_) => "FIXNUM",
        ObjectRef::Character(_) => "CHARACTER",
        ObjectRef::Cons(_) => "CONS",
        ObjectRef::Symbol(_) => {
            if object == Word::NIL {
                "NULL"
            } else if crate::typep::is_keyword(ctx, object).map_err(|_| ObjectError::TypeError)? {
                "KEYWORD"
            } else {
                "SYMBOL"
            }
        }
        ObjectRef::HashTable(_) => "HASH-TABLE",
        ObjectRef::String(_) => "SIMPLE-STRING",
        ObjectRef::SimpleVector(_) => "SIMPLE-VECTOR",
        ObjectRef::SpecializedArray(_) => {
            if ncl_object::specialized_array_element_type(ctx, object)?
                == ncl_object::ArrayElementType::Bit
            {
                "SIMPLE-BIT-VECTOR"
            } else {
                "SIMPLE-ARRAY"
            }
        }
        ObjectRef::Array(_) => "ARRAY",
        ObjectRef::Function(_) => "COMPILED-FUNCTION",
        ObjectRef::Closure(_) => "FUNCTION",
        ObjectRef::Instance(_) => "STANDARD-OBJECT",
        ObjectRef::Structure(_) => "STRUCTURE-OBJECT",
        ObjectRef::Bignum(_) => "BIGNUM",
        ObjectRef::Ratio(_) => "RATIO",
        ObjectRef::DoubleFloat(_) => "DOUBLE-FLOAT",
        ObjectRef::Complex(_) => "COMPLEX",
        ObjectRef::Package(_) => "PACKAGE",
        ObjectRef::Readtable(_) => "READTABLE",
        ObjectRef::Stream(_) => "STREAM",
        _ => "T", // check-added-lines: allow(wildcard) ObjectRef is non_exhaustive; residual kinds are simply of type T.
    })
}

fn type_of_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = args.required(0)?;
    if let Some(class_type) = crate::instance_type::instance_class_type(ctx, runtime, object)? {
        return Ok(class_type);
    }
    let name = type_of_name(ctx, object)?;
    intern_common_lisp(ctx, runtime, name)
}

/// An expansion that fails leaves SUBTYPEP uncertain, but an expander that
/// is unwinding ends the call before anything else runs.
fn expand_for_subtypep(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    specifier: Word,
) -> Result<Result<HeapRootedWord, crate::TypeError>, ObjectError> {
    let expanded = crate::expand_deftype_specifier(ctx, runtime, specifier)
        .and_then(|word| HeapRootedWord::new(ctx, word).map_err(crate::TypeError::from));
    match expanded {
        Err(crate::TypeError::Object(error)) if ctx.is_unwinding() => Err(error),
        expanded => Ok(expanded),
    }
}

fn subtypep_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let type1 = HeapRootedWord::new(ctx, args.required(0)?)?;
    let type2 = HeapRootedWord::new(ctx, args.required(1)?)?;
    let expanded1 = expand_for_subtypep(ctx, runtime, type1.get())?;
    let expanded2 = expand_for_subtypep(ctx, runtime, type2.get())?;
    let spec1 = match &expanded1 {
        Ok(word) => crate::parse_type_specifier_with_runtime(ctx, runtime, word.get()),
        Err(error) => Err(error.clone()),
    };
    let spec2 = match &expanded2 {
        Ok(word) => crate::parse_type_specifier_with_runtime(ctx, runtime, word.get()),
        Err(error) => Err(error.clone()),
    };
    // Every failure mode (an unresolved `TypeError` from `subtypep`, or a
    // specifier that fails to parse at all) is treated as "cannot determine"
    // rather than a hard error, matching CLHS's permission for SUBTYPEP to
    // report uncertainty via its second value.
    let (is_sub, definite) = match (spec1, spec2) {
        (Ok(spec1), Ok(spec2)) => {
            subtypep_with_class_graph(ctx, runtime, &spec1, &spec2).unwrap_or_default()
        }
        (Err(_), _) | (_, Err(_)) => (false, false),
    };
    values.set(&[bool_word(is_sub), bool_word(definite)]);
    Ok(bool_word(is_sub))
}

#[path = "builtins_coerce.rs"]
mod coercion;
use coercion::coerce_builtin;
pub(crate) use coercion::real_to_f64;

include!("builtins_subtypep.rs");

#[cfg(test)]
#[path = "tests_subtypep.rs"]
mod subtypep_tests;
