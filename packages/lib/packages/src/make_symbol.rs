use crate::argument_errors::type_error;
use ncl_object::{
    BuiltinArgs, BuiltinName, MultipleValues, ObjectError, ObjectType, Parameter, ParameterType,
    Runtime, ThreadContext, Word, make_string, make_symbol,
};

pub(super) const PARAMETER: Parameter = Parameter {
    name: BuiltinName::new("NAME"),
    ty: ParameterType::StringDesignator,
};

pub(super) fn builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let source = args.required(0)?;
    let Some(text) = ncl_arrays::string_text(ctx, source)? else {
        return Err(type_error(ctx, source, ObjectType::String));
    };
    let name = make_string(ctx, runtime, &text)?;
    make_symbol(ctx, runtime, name)
}
