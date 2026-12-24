use super::{
    Builtin, BuiltinArgs, BuiltinIdentifier, BuiltinImplementation, BuiltinName, BuiltinPackage,
    COMMON_LISP, LambdaList, Local, MultipleValues, NCL_MOP, ObjectError, Package, Registration,
    Runtime, Scope, ThreadContext, Word, allocate_standard_method, class_name_builtin,
    clos_dispatch_builtin, dispatch_push_handle, method_registry_entry,
    set_generic_function_mapping, set_generic_required_arity, set_method_registry, symbol_function,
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
const CLASS: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("CLASS"),
    ty: ncl_object::ParameterType::Any,
};
const INSTANCE: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("INSTANCE"),
    ty: ncl_object::ParameterType::Any,
};
const SLOT_NAME: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("SLOT-NAME"),
    ty: ncl_object::ParameterType::Any,
};
const OPERATION: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("OPERATION"),
    ty: ncl_object::ParameterType::Any,
};
const NEW_VALUE: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("NEW-VALUE"),
    ty: ncl_object::ParameterType::Any,
};
const CLASS_NAME_LAMBDA_LIST: LambdaList = LambdaList::fixed(&[CLASS]);
const SLOT_MISSING_LAMBDA_LIST: LambdaList =
    LambdaList::with_optional(&[CLASS, INSTANCE, SLOT_NAME, OPERATION], &[NEW_VALUE]);
const SLOT_UNBOUND_LAMBDA_LIST: LambdaList = LambdaList::fixed(&[CLASS, INSTANCE, SLOT_NAME]);

pub fn register_method_combination_packages(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    runtime.ensure_package(ctx, NCL_MOP)?;
    let common_lisp = runtime.ensure_package(ctx, COMMON_LISP)?;
    let externals = ["NO-APPLICABLE-METHOD", "SLOT-MISSING", "SLOT-UNBOUND"];
    for external in externals {
        let (symbol, _) = Package::from_word(common_lisp).intern(ctx, runtime, external)?;
        let name = ncl_object::symbol_name(ctx, symbol)?;
        ncl_packages::PackageOperations::export(
            Package::from_word(common_lisp),
            ctx,
            runtime,
            name,
        )?;
    }
    Ok(())
}

/// A standard generic function that has one method, on T, from the start.
#[derive(Clone, Copy)]
pub struct DefaultedGenericFunction {
    pub name: &'static str,
    pub default_method: &'static str,
    pub parameters: &'static [&'static str],
}

const DEFAULTED_GENERIC_FUNCTIONS: [DefaultedGenericFunction; 4] = [
    DefaultedGenericFunction {
        name: "CLASS-NAME",
        default_method: "%CLASS-NAME-DEFAULT",
        parameters: &["%CLASS-NAME-CLASS"],
    },
    DefaultedGenericFunction {
        name: "NO-APPLICABLE-METHOD",
        default_method: "%NO-APPLICABLE-METHOD-DEFAULT",
        parameters: &["%NO-APPLICABLE-METHOD-GENERIC-FUNCTION"],
    },
    DefaultedGenericFunction {
        name: "SLOT-MISSING",
        default_method: "%SLOT-MISSING-DEFAULT",
        parameters: &[
            "%SLOT-MISSING-CLASS",
            "%SLOT-MISSING-INSTANCE",
            "%SLOT-MISSING-SLOT-NAME",
            "%SLOT-MISSING-OPERATION",
        ],
    },
    DefaultedGenericFunction {
        name: "SLOT-UNBOUND",
        default_method: "%SLOT-UNBOUND-DEFAULT",
        parameters: &[
            "%SLOT-UNBOUND-CLASS",
            "%SLOT-UNBOUND-INSTANCE",
            "%SLOT-UNBOUND-SLOT-NAME",
        ],
    },
];

pub fn initialize_defaulted_generic_functions(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    for generic in DEFAULTED_GENERIC_FUNCTIONS {
        initialize_defaulted_generic_function(ctx, runtime, generic)?;
    }
    Ok(())
}

pub fn initialize_defaulted_generic_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    generic: DefaultedGenericFunction,
) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let generic_name = scope.intern(runtime, COMMON_LISP, generic.name)?;
    let generic_function_word =
        symbol_function(scope.context(), scope.get(generic_name).as_word())?;
    let generic_function = scope.root(Local::from_word(generic_function_word));

    let method_function_name = scope.intern(runtime, NCL_MOP, generic.default_method)?;
    let method_function_word =
        symbol_function(scope.context(), scope.get(method_function_name).as_word())?;
    let method_function = scope.root(Local::from_word(method_function_word));

    let t = scope.intern(runtime, COMMON_LISP, "T")?;
    let mut specializers = scope.root_many(&[]);
    for parameter in generic.parameters {
        let parameter = scope.intern(runtime, NCL_MOP, parameter)?;
        let mut specializer_fields = scope.root_many(&[]);
        dispatch_push_handle(&mut scope, &mut specializer_fields, parameter);
        dispatch_push_handle(&mut scope, &mut specializer_fields, t);
        let specializer = scope.make_list(runtime, &specializer_fields)?;
        dispatch_push_handle(&mut scope, &mut specializers, specializer);
    }
    let specializers = scope.make_list(runtime, &specializers)?;

    let method = allocate_standard_method(&mut scope, runtime)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let unknown = scope.root(Local::from_word(Word::TRUE));
    let entry = method_registry_entry(
        &mut scope,
        runtime,
        specializers,
        nil,
        method_function,
        method,
        nil,
        nil,
        unknown,
    )?;
    let mut entries = scope.root_many(&[]);
    dispatch_push_handle(&mut scope, &mut entries, entry);
    let registry = scope.make_list(runtime, &entries)?;
    set_method_registry(&mut scope, runtime, generic_name, registry)?;
    set_generic_function_mapping(&mut scope, runtime, generic_function, generic_name)?;
    set_generic_required_arity(&mut scope, runtime, generic_name, generic.parameters.len())?;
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
        adapted_registration(
            BuiltinPackage::CommonLisp,
            "CLASS-NAME",
            CLASS_NAME_LAMBDA_LIST,
            class_name_generic_function_builtin,
        ),
        adapted_registration(
            BuiltinPackage::NclMop,
            "%CLASS-NAME-DEFAULT",
            CLASS_NAME_LAMBDA_LIST,
            class_name_builtin,
        ),
        adapted_registration(
            BuiltinPackage::CommonLisp,
            "SLOT-MISSING",
            SLOT_MISSING_LAMBDA_LIST,
            slot_missing_generic_function_builtin,
        ),
        adapted_registration(
            BuiltinPackage::NclMop,
            "%SLOT-MISSING-DEFAULT",
            SLOT_MISSING_LAMBDA_LIST,
            slot_missing_default_method_builtin,
        ),
        adapted_registration(
            BuiltinPackage::CommonLisp,
            "SLOT-UNBOUND",
            SLOT_UNBOUND_LAMBDA_LIST,
            slot_unbound_generic_function_builtin,
        ),
        adapted_registration(
            BuiltinPackage::NclMop,
            "%SLOT-UNBOUND-DEFAULT",
            SLOT_UNBOUND_LAMBDA_LIST,
            slot_unbound_default_method_builtin,
        ),
    ]
}

fn adapted_registration(
    package: BuiltinPackage,
    name: &'static str,
    lambda_list: LambdaList,
    callback: ncl_object::RustBuiltin,
) -> Registration {
    Registration {
        identifier: BuiltinIdentifier::new(package, BuiltinName::new(name)),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list,
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            callback,
            |args| Ok(copy_builtin_arguments(args)),
        ),
    }
}

fn copy_builtin_arguments(args: &BuiltinArgs<'_>) -> Vec<Word> {
    args.as_slice().to_vec()
}

pub fn dispatch_standard_generic_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let arguments = scope.root_many(
        &args
            .as_slice()
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let name = scope.intern(runtime, COMMON_LISP, name)?;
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

fn no_applicable_method_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "NO-APPLICABLE-METHOD", args, values)
}

fn class_name_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "CLASS-NAME", args, values)
}

fn slot_missing_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "SLOT-MISSING", args, values)
}

/// CLHS SLOT-MISSING: the default method signals an error.
const fn slot_missing_default_method_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::TypeError)
}

fn slot_unbound_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "SLOT-UNBOUND", args, values)
}

fn slot_unbound_default_method_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let error = ncl_object::LispError::CellError(ncl_object::CellError::UnboundSlot {
        instance: args.required(1)?,
        name: args.required(2)?,
    });
    ctx.set_pending_lisp_error(error);
    Err(ObjectError::TypeError)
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

#[cfg(test)]
#[path = "tests/defaulted_generic_tests.rs"]
mod defaulted_generic_tests;
