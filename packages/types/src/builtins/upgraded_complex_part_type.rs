//! `UPGRADED-COMPLEX-PART-TYPE`.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, HeapRootedWord, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

use super::{OBJECT, expand_for_subtypep, intern_common_lisp};
use crate::{NamedType, TypeSpecifier, parse_type_specifier_with_runtime, subtypep};

pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("UPGRADED-COMPLEX-PART-TYPE"),
        ),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: ncl_object::LambdaList::with_optional(&[OBJECT], &[OBJECT]),
                convention: BuiltinConvention::Adapted,
            },
            upgraded_complex_part_type_builtin,
            |args| Ok(args.as_slice().to_vec()),
        ),
    )?;
    Ok(())
}

/// NCL holds a complex number's parts as rationals or as double floats, so
/// those are the upgraded part types; a type spanning both upgrades to `REAL`.
fn upgraded_complex_part_type_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let type_word = HeapRootedWord::new(ctx, args.required(0)?)?;
    let expanded = expand_for_subtypep(ctx, runtime, type_word.get())??;
    let spec = parse_type_specifier_with_runtime(ctx, runtime, expanded.get())?;
    let is_within = |named| subtypep(&spec, &TypeSpecifier::Named(named)).map(|(within, _)| within);
    let name = if is_within(NamedType::Nil)? {
        return Ok(Word::NIL);
    } else if is_within(NamedType::Rational)? {
        "RATIONAL"
    } else if is_within(NamedType::Float)? {
        "DOUBLE-FLOAT"
    } else if is_within(NamedType::Real)? {
        "REAL"
    } else {
        return Err(ObjectError::TypeError);
    };
    intern_common_lisp(ctx, runtime, name)
}
