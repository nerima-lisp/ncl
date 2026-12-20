use super::super::{
    LIST, Parameter, butlast_builtin, last_builtin, nbutlast_builtin, register_adapted,
};
use ncl_object::{
    Builtin, BuiltinConvention, BuiltinName, LambdaList, ObjectError, ParameterType, Runtime,
    RustBuiltin, ThreadContext,
};

const COUNT: Parameter = Parameter {
    name: BuiltinName::new("count"),
    ty: ParameterType::Integer,
};

pub(super) fn register(runtime: &Runtime, ctx: &mut ThreadContext) -> Result<(), ObjectError> {
    [
        ("LAST", last_builtin as RustBuiltin),
        ("BUTLAST", butlast_builtin),
        ("NBUTLAST", nbutlast_builtin),
    ]
    .into_iter()
    .try_for_each(|(name, function)| {
        register_adapted(
            runtime,
            ctx,
            name,
            Builtin {
                lambda_list: LambdaList::with_optional(&[LIST], &[COUNT]),
                convention: BuiltinConvention::Adapted,
            },
            function,
        )
    })
}
