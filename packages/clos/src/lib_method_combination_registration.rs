use super::{
    Builtin, BuiltinArgs, BuiltinIdentifier, BuiltinImplementation, BuiltinName, BuiltinPackage,
    COMMON_LISP, Handle, LambdaList, Local, MultipleValues, NCL_MOP, ObjectError, Package,
    Registration, Runtime, Scope, ThreadContext, Word, allocate_standard_method,
    class_name_builtin, clos_dispatch_builtin, dispatch_push_handle, method_registry_entry,
    register_dispatch_symbols, set_generic_function_mapping, set_generic_required_arity,
    set_method_registry, symbol_function,
};

const NO_APPLICABLE_METHOD_GENERIC_FUNCTION: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("GENERIC-FUNCTION"),
    ty: ncl_object::ParameterType::Any,
};
const NO_APPLICABLE_METHOD_ARGUMENTS: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("FUNCTION-ARGUMENTS"),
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
    register_dispatch_symbols(ctx, runtime)?;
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
    let name = scope.intern(runtime, COMMON_LISP, generic.name)?;
    initialize_generic_function(
        &mut scope,
        runtime,
        name,
        generic.parameters,
        &[("T", generic.default_method)],
    )
}

/// Make the function of the symbol `name` a standard generic function with one
/// method for each of `methods`: the class that the first parameter
/// specializes on, and the `NCL-MOP` name of the method function.
pub fn initialize_generic_function<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: Handle<'ctx>,
    parameters: &[&str],
    methods: &[(&str, &str)],
) -> Result<(), ObjectError> {
    let expanded = methods
        .iter()
        .map(|(class, function)| {
            let mut classes = vec!["T"; parameters.len()];
            if let Some(first) = classes.first_mut() {
                *first = class;
            }
            (classes, *function)
        })
        .collect::<Vec<_>>();
    let methods = expanded
        .iter()
        .map(|(classes, function)| (classes.as_slice(), *function))
        .collect::<Vec<_>>();
    initialize_generic_function_entries(scope, runtime, name, parameters, &methods, false)
}

pub fn initialize_generic_function_with_specializers<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: Handle<'ctx>,
    parameters: &[&str],
    methods: &[(&[&str], &str)],
) -> Result<(), ObjectError> {
    initialize_generic_function_entries(scope, runtime, name, parameters, methods, true)
}

fn initialize_generic_function_entries<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: Handle<'ctx>,
    parameters: &[&str],
    methods: &[(&[&str], &str)],
    resolve_classes: bool,
) -> Result<(), ObjectError> {
    let function = symbol_function(scope.context(), scope.get(name).as_word())?;
    if resolve_classes && function.is_unbound() {
        return Err(ObjectError::UndefinedFunction);
    }
    let function = scope.root(Local::from_word(function));
    let mut entries = scope.root_many(&[]);
    for (classes, method_function) in methods {
        let entry = initial_method_entry(
            scope,
            runtime,
            parameters,
            classes,
            method_function,
            resolve_classes,
        )?;
        dispatch_push_handle(scope, &mut entries, entry);
    }
    let registry = scope.make_list(runtime, &entries)?;
    set_method_registry(scope, runtime, name, registry)?;
    set_generic_function_mapping(scope, runtime, function, name)?;
    set_generic_required_arity(scope, runtime, name, parameters.len())
}

fn initial_method_entry<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    parameters: &[&str],
    classes: &[&str],
    method_function: &str,
    resolve_classes: bool,
) -> Result<Handle<'ctx>, ObjectError> {
    if parameters.len() != classes.len() {
        return Err(ObjectError::Layout);
    }
    let function_name = scope.intern(runtime, NCL_MOP, method_function)?;
    let function = symbol_function(scope.context(), scope.get(function_name).as_word())?;
    if resolve_classes && function.is_unbound() {
        return Err(ObjectError::UndefinedFunction);
    }
    let function = scope.root(Local::from_word(function));
    let mut specializers = scope.root_many(&[]);
    for (parameter, class) in parameters.iter().zip(classes) {
        let resolved = if resolve_classes {
            let class = runtime
                .class(scope.context_mut(), class)
                .filter(|class| !class.is_unbound() && *class != Word::fixnum(1))
                .ok_or(ObjectError::Layout)?;
            Some(scope.root(Local::from_word(class)))
        } else {
            None
        };
        let parameter = scope.intern(runtime, NCL_MOP, parameter)?;
        let (package, class) = class
            .strip_prefix("NCL-MOP::")
            .map_or((COMMON_LISP, *class), |name| (NCL_MOP, name));
        let class = scope.intern(runtime, package, class)?;
        let mut fields = scope.root_many(&[]);
        dispatch_push_handle(scope, &mut fields, parameter);
        dispatch_push_handle(scope, &mut fields, class);
        if let Some(resolved) = resolved {
            dispatch_push_handle(scope, &mut fields, resolved);
        }
        let specializer = scope.make_list(runtime, &fields)?;
        dispatch_push_handle(scope, &mut specializers, specializer);
    }
    let specializers = scope.make_list(runtime, &specializers)?;
    let method = allocate_standard_method(scope, runtime)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let unknown = scope.root(Local::from_word(Word::TRUE));
    method_registry_entry(
        scope,
        runtime,
        specializers,
        nil,
        function,
        method,
        nil,
        nil,
        unknown,
    )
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
                        &[NO_APPLICABLE_METHOD_GENERIC_FUNCTION],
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

pub fn adapted_registration(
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
    dispatch_generic_function(ctx, runtime, (COMMON_LISP, name), args.as_slice(), values)
}

/// Call the generic function of the symbol `(package, name)`.
pub fn dispatch_generic_function(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    (package, name): (&str, &str),
    args: &[Word],
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let arguments = scope.root_many(
        &args
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    );
    let name = scope.intern(runtime, package, name)?;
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
        scope.root(Local::from_word(args.required(0)?));
    Err(simple_error(
        &mut scope,
        runtime,
        "No applicable method for generic function ~S.",
        &[generic_function],
    )?)
}

/// Make a `SIMPLE-ERROR` pending and return the error that reports it.
pub fn simple_error<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    control: &str,
    arguments: &[Handle<'ctx>],
) -> Result<ObjectError, ObjectError> {
    let mut rooted = scope.root_many(&[]);
    for argument in arguments {
        dispatch_push_handle(scope, &mut rooted, *argument);
    }
    let format_arguments = scope.make_list(runtime, &rooted)?;
    let format_control = scope.make_string(runtime, &control.chars().collect::<Vec<_>>())?;
    let error = ncl_object::LispError::SimpleError {
        format_control: scope.get(format_control).as_word(),
        format_arguments: scope.get(format_arguments).as_word(),
    };
    scope.context_mut().set_pending_lisp_error(error);
    Ok(ObjectError::TypeError)
}

#[cfg(test)]
#[path = "tests/defaulted_generic_tests.rs"]
mod defaulted_generic_tests;
