use super::{
    Builtin, BuiltinArgs, BuiltinIdentifier, BuiltinImplementation, BuiltinName, BuiltinPackage,
    COMMON_LISP, LambdaList, Local, MultipleValues, NCL_MOP, ObjectError, Package, Registration,
    Runtime, Scope, ThreadContext, Word, allocate_standard_method, clos_dispatch_builtin,
    dispatch_push_handle, method_registry_entry, set_generic_function_mapping,
    set_generic_required_arity, set_method_registry, symbol_function,
};

const NO_APPLICABLE_METHOD_GENERIC_FUNCTION: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("GENERIC-FUNCTION"),
    ty: ncl_object::ParameterType::Any,
};
const NO_APPLICABLE_METHOD_ARGUMENTS: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("FUNCTION-ARGUMENTS"),
    ty: ncl_object::ParameterType::Any,
};
const METHOD_NEXT_METHODS: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("NEXT-METHODS"),
    ty: ncl_object::ParameterType::Any,
};
const METHOD_CURRENT_ARGUMENTS: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("CURRENT-ARGUMENTS"),
    ty: ncl_object::ParameterType::Any,
};

pub fn register_method_combination_packages(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    runtime.ensure_package(ctx, NCL_MOP)?;
    let common_lisp = runtime.ensure_package(ctx, COMMON_LISP)?;
    let (symbol, _) =
        Package::from_word(common_lisp).intern(ctx, runtime, "NO-APPLICABLE-METHOD")?;
    let name = ncl_object::symbol_name(ctx, symbol)?;
    if !ncl_packages::PackageOperations::export(
        Package::from_word(common_lisp),
        ctx,
        runtime,
        name,
    )? {
        return Err(ObjectError::Layout);
    }
    Ok(())
}

pub fn initialize_no_applicable_method_generic_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let generic_name = scope.intern(runtime, COMMON_LISP, "NO-APPLICABLE-METHOD")?;
    let generic_function_word =
        symbol_function(scope.context(), scope.get(generic_name).as_word())?;
    let generic_function = scope.root(Local::from_word(generic_function_word));

    let method_function_name = scope.intern(runtime, NCL_MOP, "%NO-APPLICABLE-METHOD-DEFAULT")?;
    let method_function_word =
        symbol_function(scope.context(), scope.get(method_function_name).as_word())?;
    let method_function = scope.root(Local::from_word(method_function_word));

    let parameter = scope.intern(runtime, NCL_MOP, "%NO-APPLICABLE-METHOD-GENERIC-FUNCTION")?;
    let t = scope.intern(runtime, COMMON_LISP, "T")?;
    let mut specializer_fields = scope.root_many(&[]);
    dispatch_push_handle(&mut scope, &mut specializer_fields, parameter);
    dispatch_push_handle(&mut scope, &mut specializer_fields, t);
    let specializer = scope.make_list(runtime, &specializer_fields)?;
    let mut specializers = scope.root_many(&[]);
    dispatch_push_handle(&mut scope, &mut specializers, specializer);
    let specializers = scope.make_list(runtime, &specializers)?;

    let method = allocate_standard_method(&mut scope, runtime)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let entry = method_registry_entry(
        &mut scope,
        runtime,
        specializers,
        nil,
        method_function,
        method,
        nil,
        nil,
    )?;
    let mut entries = scope.root_many(&[]);
    dispatch_push_handle(&mut scope, &mut entries, entry);
    let registry = scope.make_list(runtime, &entries)?;
    set_method_registry(&mut scope, runtime, generic_name, registry)?;
    set_generic_function_mapping(&mut scope, runtime, generic_function, generic_name)?;
    set_generic_required_arity(&mut scope, runtime, generic_name, 1)?;
    Ok(())
}

pub fn generic_method_registrations() -> Vec<Registration> {
    vec![
        Registration {
            identifier: BuiltinIdentifier::new(
                BuiltinPackage::CommonLisp,
                BuiltinName::new("NO-APPLICABLE-METHOD"),
            ),
            implementation: BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_rest(
                        &[NO_APPLICABLE_METHOD_GENERIC_FUNCTION],
                        NO_APPLICABLE_METHOD_ARGUMENTS,
                    ),
                    convention: ncl_object::BuiltinConvention::Adapted,
                },
                no_applicable_method_generic_function_builtin,
                |args| Ok(copy_builtin_arguments(args)),
            ),
        },
        Registration {
            identifier: BuiltinIdentifier::new(
                BuiltinPackage::NclMop,
                BuiltinName::new("%NO-APPLICABLE-METHOD-DEFAULT"),
            ),
            implementation: BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_rest(
                        &[
                            METHOD_NEXT_METHODS,
                            METHOD_CURRENT_ARGUMENTS,
                            NO_APPLICABLE_METHOD_GENERIC_FUNCTION,
                        ],
                        NO_APPLICABLE_METHOD_ARGUMENTS,
                    ),
                    convention: ncl_object::BuiltinConvention::Adapted,
                },
                no_applicable_method_default_method_builtin,
                |args| Ok(copy_builtin_arguments(args)),
            ),
        },
    ]
}

fn copy_builtin_arguments(args: &BuiltinArgs<'_>) -> Vec<Word> {
    args.as_slice().to_vec()
}

fn no_applicable_method_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.intern(runtime, COMMON_LISP, "NO-APPLICABLE-METHOD")?;
    let arguments = scope.root_many(
        &args
            .as_slice()
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let argument_list = scope.make_list(runtime, &arguments)?;
    let dispatch_args = [
        scope.get(name).as_word(),
        scope.get(argument_list).as_word(),
    ];
    clos_dispatch_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&dispatch_args),
        values,
    )
}

fn no_applicable_method_default_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let generic_function: ncl_object::Handle<'_, Word> =
        scope.root(Local::from_word(args.required(2)?));
    let format_control = scope.make_string(
        runtime,
        &"No applicable method for generic function ~S."
            .chars()
            .collect::<Vec<_>>(),
    )?;
    let argument_values =
        scope.root_many(&[Local::from_word(scope.get(generic_function).as_word())]);
    let format_arguments = scope.make_list(runtime, &argument_values)?;
    let pending_error = ncl_object::LispError::SimpleError {
        format_control: scope.get(format_control).as_word(),
        format_arguments: scope.get(format_arguments).as_word(),
    };
    scope.context_mut().set_pending_lisp_error(pending_error);
    Err(ObjectError::TypeError)
}
