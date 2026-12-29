use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, MultipleValues, ObjectError, Parameter, ParameterType,
    Runtime as ObjectRuntime, ThreadContext, Word,
};

use super::modules;
const LOAD_PATH: &[Parameter] = &[Parameter {
    name: BuiltinName::new("FILESPEC"),
    ty: ParameterType::Any,
}];
const LOAD_REST: Parameter = Parameter {
    name: BuiltinName::new("OPTIONS"),
    ty: ParameterType::Any,
};

pub fn register_builtin(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
) -> Result<(), ObjectError> {
    object.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("LOAD")),
        BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(LOAD_PATH, LOAD_REST),
                convention: BuiltinConvention::Adapted,
            },
            load_builtin,
            |args| Ok(args.as_slice().to_vec()),
        )
        .with_nested_evaluation(),
    )?;
    modules::register(ctx, object)
}

fn load_builtin(
    ctx: &mut ThreadContext,
    object: &ObjectRuntime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    object.load_port(ctx, args, values)
}
