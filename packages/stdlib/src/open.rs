use ncl_object::{
    Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, BuiltinName,
    BuiltinPackage, LambdaList, MultipleValues, ObjectError, ObjectRef, Parameter, ParameterType,
    RootSlot, Runtime, ThreadContext, Word, classify_object, with_rooted_slice,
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

fn open(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    pass_arguments(args).and_then(|arguments| {
        with_rooted_slice(ctx, &arguments, |ctx, roots| {
            roots
                .iter()
                .take(1)
                .try_for_each(|first| {
                    if matches!(classify_object(ctx, first.get()), ObjectRef::Instance(_)) {
                        ncl_lib_pathnames::namestring_builtin(
                            ctx,
                            runtime,
                            &BuiltinArgs::new(&[first.get()]),
                            values,
                        )
                        .map(|namestring| first.set(namestring))
                    } else {
                        Ok(())
                    }
                })
                .and_then(|()| {
                    let words = ncl_object::current_words(roots);
                    let slots: Vec<_> = roots.iter().map(RootSlot::new).collect();
                    ncl_lib_streams::file::open_adapter(
                        ctx,
                        runtime,
                        &BuiltinArgs::from_rooted(&words, &slots),
                        values,
                    )
                })
        })
    })
}
