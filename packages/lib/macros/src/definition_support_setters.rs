//! Setters that store in a function cell or a property list.

use ncl_object::{
    BuiltinArgs, BuiltinPackage, LambdaList, MultipleValues, ObjectError, Runtime, RustBuiltin,
    ThreadContext, Word,
};

use super::{PROPERTY, SYMBOL, VALUE, checked_symbol, set_fdefinition_builtin, set_plist_property};

const PLIST: ncl_object::Parameter = ncl_object::Parameter {
    name: ncl_object::BuiltinName::new("PLIST"),
    ty: ncl_object::ParameterType::Any,
};

pub(super) const BUILTINS: &[(BuiltinPackage, &str, RustBuiltin, LambdaList)] = &[
    (
        BuiltinPackage::NclExt,
        "SYMBOL-FUNCTION-SET",
        set_symbol_function_builtin,
        LambdaList::fixed(&[SYMBOL, VALUE]),
    ),
    (
        BuiltinPackage::NclExt,
        "GETF-SET",
        set_getf_builtin,
        LambdaList::fixed(&[PLIST, PROPERTY, VALUE]),
    ),
];

/// `(NCL-EXT::SYMBOL-FUNCTION-SET symbol function)`. Unlike
/// `NCL-EXT::FDEFINITION-SET`, it rejects a `(setf symbol)` name.
fn set_symbol_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    checked_symbol(ctx, args.required(0)?)?;
    set_fdefinition_builtin(ctx, runtime, args, values)
}

/// `(NCL-EXT::GETF-SET plist indicator value)` returns the property list to
/// store: `plist` itself when it already has the indicator.
fn set_getf_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    set_plist_property(
        ctx,
        runtime,
        args.required(0)?,
        args.required(1)?,
        args.required(2)?,
    )
}
