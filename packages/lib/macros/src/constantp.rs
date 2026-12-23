//! The `CONSTANTP` function.

use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, MultipleValues, ObjectError, ObjectRef, Parameter, ParameterType,
    Runtime, ThreadContext, Word, car, cdr, classify_object, symbol_is_constant, symbol_package,
};

const FORM: Parameter = Parameter {
    name: BuiltinName::new("FORM"),
    ty: ParameterType::Any,
};

fn constantp_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    // Interned before FORM is read, so no allocation can move it afterwards.
    let quote = crate::symbol(ctx, runtime, "QUOTE")?;
    let true_symbol = crate::symbol(ctx, runtime, "T")?;
    let keyword = runtime.ensure_package(ctx, "KEYWORD")?;
    let form = args.get(0).ok_or(ObjectError::TypeError)?;
    let class = classify_object(ctx, form);
    let constant = if matches!(class, ObjectRef::Symbol(_)) {
        form == Word::NIL
            || form == true_symbol
            || symbol_is_constant(ctx, form)?
            || symbol_package(ctx, form)? == keyword
    } else if matches!(class, ObjectRef::Cons(_)) {
        let rest = cdr(ctx, form)?;
        car(ctx, form)? == quote && rest.is_cons() && cdr(ctx, rest)? == Word::NIL
    } else {
        true
    };
    Ok(if constant { Word::TRUE } else { Word::NIL })
}

pub fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("CONSTANTP")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_optional(&[FORM], &[super::ENVIRONMENT]),
                convention: BuiltinConvention::Adapted,
            },
            constantp_builtin,
            |args| {
                Ok((0..args.len())
                    .filter_map(|index| args.get(index))
                    .collect())
            },
        ),
    )?;
    Ok(())
}
