use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, MultipleValues, ObjectError, Parameter, ParameterType, Runtime,
    ThreadContext, Word, with_rooted_slice,
};

pub fn register(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    const REQUIRED: &[Parameter] = &[Parameter {
        name: BuiltinName::new("namestring"),
        ty: ParameterType::Any,
    }];
    let rest = Parameter {
        name: BuiltinName::new("options"),
        ty: ParameterType::Any,
    };
    let descriptor = Builtin {
        lambda_list: LambdaList::with_rest(REQUIRED, rest),
        convention: BuiltinConvention::Adapted,
    };
    runtime
        .register_builtin(
            ctx,
            BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new("OPEN")),
            BuiltinImplementation::adapted(descriptor, open, pass_arguments),
        )
        .map(|_| ())
}

fn pass_arguments(args: &BuiltinArgs<'_>) -> Result<Vec<Word>, ObjectError> {
    (0..args.len()).map(|index| args.required(index)).collect()
}

/// `OPEN` on any pathname designator. The stream keeps the pathname, and the host file is the one
/// a logical pathname translates to.
fn open(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let arguments = pass_arguments(args)?;
    with_rooted_slice(ctx, &arguments, |ctx, roots| {
        for first in roots.iter_mut().take(1) {
            *first = ncl_lib_pathnames::pathname_from_designator(ctx, runtime, *first)?;
        }
        let path = ncl_lib_pathnames::resolve_file(ctx, runtime, &BuiltinArgs::new(roots))?;
        let path = path.to_string_lossy();
        ncl_lib_streams::file::open_file(ctx, runtime, &path, &BuiltinArgs::new(roots))
    })
}
