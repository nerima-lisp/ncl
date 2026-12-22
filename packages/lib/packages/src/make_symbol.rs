use crate::argument_errors::type_error;
use crate::introspection::string_designator_text;
use ncl_object::{
    BuiltinArgs, BuiltinName, MultipleValues, ObjectError, ObjectRef, ObjectType, Parameter,
    ParameterType, Runtime, ThreadContext, Word, classify_object, make_string, make_symbol,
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
    let text = if matches!(classify_object(ctx, source), ObjectRef::String(_)) {
        string_designator_text(ctx, source)
    } else {
        Err(type_error(ctx, source, ObjectType::String))
    };
    let name = make_string(ctx, runtime, &text?.chars().collect::<Vec<_>>())?;
    make_symbol(ctx, runtime, name)
}
