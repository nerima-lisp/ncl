//! Standard generic functions whose first methods are Rust builtins:
//! `MAKE-LOAD-FORM`, `FUNCTION-KEYWORDS`, `NO-NEXT-METHOD`,
//! `(SETF CLASS-NAME)` and `(SETF DOCUMENTATION)`.

use super::lib_method_combination_registration::{
    adapted_registration, dispatch_generic_function, dispatch_standard_generic_function,
    initialize_generic_function, initialize_generic_function_with_specializers, simple_error,
};
use super::{
    BuiltinArgs, BuiltinIdentifier, BuiltinImplementation, BuiltinName, BuiltinPackage,
    COMMON_LISP, FunctionObject, Handle, LambdaList, Local, MultipleValues, NCL_MOP, ObjectError,
    ObjectRef, Registration, Runtime, Scope, ThreadContext, Word, class_name_builtin,
    classify_object, dispatch_list_to_handles, form_elements, intern_names,
    lookup_class_designator, make_form, method_entry, quoted, set_class_name_builtin,
    set_generic_lambda_list, symbol_function, symbol_name_string,
};

const fn parameter(name: &'static str) -> ncl_object::Parameter {
    ncl_object::Parameter {
        name: BuiltinName::new(name),
        ty: ncl_object::ParameterType::Any,
    }
}

const NEW_VALUE: ncl_object::Parameter = parameter("NEW-VALUE");
const OBJECT: ncl_object::Parameter = parameter("OBJECT");
const LOAD_FORM_LAMBDA_LIST: LambdaList =
    LambdaList::with_optional(&[OBJECT], &[parameter("ENVIRONMENT")]);
const KEYWORDS_LAMBDA_LIST: LambdaList = LambdaList::fixed(&[parameter("METHOD")]);
const NO_NEXT_METHOD_LAMBDA_LIST: LambdaList = LambdaList::with_rest(
    &[parameter("GENERIC-FUNCTION"), parameter("METHOD")],
    parameter("ARGUMENTS"),
);
const SET_CLASS_NAME_LAMBDA_LIST: LambdaList = LambdaList::fixed(&[NEW_VALUE, OBJECT]);
const SET_DOCUMENTATION_LAMBDA_LIST: LambdaList =
    LambdaList::fixed(&[NEW_VALUE, OBJECT, parameter("DOC-TYPE")]);

/// The symbols that hold the generic functions `(SETF CLASS-NAME)` and
/// `(SETF DOCUMENTATION)`, as `setf_generic_name` spells them.
const SETF_CLASS_NAME: (&str, &str) = ("NCL", "(SETF COMMON-LISP::CLASS-NAME)");
const SETF_DOCUMENTATION: (&str, &str) = ("NCL", "(SETF COMMON-LISP::DOCUMENTATION)");
/// The `NCL-EXT` function that a `(SETF (DOCUMENTATION ...))` form calls.
const DOCUMENTATION_WRITER: &str = "DOCUMENTATION-SET";

pub fn registrations() -> Vec<Registration> {
    let method = |name, lambda_list, callback| {
        adapted_registration(BuiltinPackage::NclMop, name, lambda_list, callback)
    };
    vec![
        adapted_registration(
            BuiltinPackage::CommonLisp,
            "MAKE-LOAD-FORM",
            LOAD_FORM_LAMBDA_LIST,
            make_load_form,
        ),
        method(
            "%MAKE-LOAD-FORM-DEFAULT",
            LOAD_FORM_LAMBDA_LIST,
            object_load_form,
        ),
        method(
            "%MAKE-LOAD-FORM-CLASS",
            LOAD_FORM_LAMBDA_LIST,
            class_load_form,
        ),
        adapted_registration(
            BuiltinPackage::CommonLisp,
            "FUNCTION-KEYWORDS",
            KEYWORDS_LAMBDA_LIST,
            function_keywords,
        ),
        method(
            "%FUNCTION-KEYWORDS-DEFAULT",
            KEYWORDS_LAMBDA_LIST,
            method_keywords,
        ),
        adapted_registration(
            BuiltinPackage::CommonLisp,
            "NO-NEXT-METHOD",
            NO_NEXT_METHOD_LAMBDA_LIST,
            no_next_method,
        ),
        method(
            "%NO-NEXT-METHOD-DEFAULT",
            NO_NEXT_METHOD_LAMBDA_LIST,
            missing_next_method,
        ),
        method(
            "%SETF-CLASS-NAME",
            SET_CLASS_NAME_LAMBDA_LIST,
            setf_class_name,
        ),
        method(
            "%SETF-CLASS-NAME-DEFAULT",
            SET_CLASS_NAME_LAMBDA_LIST,
            set_class_name,
        ),
    ]
}

/// Attach the first methods of the generic functions of [`registrations`].
pub fn initialize(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    initialize_method_protocol_generics(&mut scope, runtime)?;
    let make_load_form = scope.intern(runtime, COMMON_LISP, "MAKE-LOAD-FORM")?;
    initialize_generic_function(
        &mut scope,
        runtime,
        make_load_form,
        &["%LOADED-OBJECT"],
        &[
            ("STANDARD-OBJECT", "%MAKE-LOAD-FORM-DEFAULT"),
            ("STRUCTURE-OBJECT", "%MAKE-LOAD-FORM-DEFAULT"),
            ("CONDITION", "%MAKE-LOAD-FORM-DEFAULT"),
            ("CLASS", "%MAKE-LOAD-FORM-CLASS"),
        ],
    )?;
    let function_keywords = scope.intern(runtime, COMMON_LISP, "FUNCTION-KEYWORDS")?;
    initialize_generic_function(
        &mut scope,
        runtime,
        function_keywords,
        &["%METHOD"],
        &[("STANDARD-METHOD", "%FUNCTION-KEYWORDS-DEFAULT")],
    )?;
    let no_next_method = scope.intern(runtime, COMMON_LISP, "NO-NEXT-METHOD")?;
    initialize_generic_function(
        &mut scope,
        runtime,
        no_next_method,
        &["%GENERIC-FUNCTION", "%METHOD"],
        &[("STANDARD-GENERIC-FUNCTION", "%NO-NEXT-METHOD-DEFAULT")],
    )?;
    initialize_setf_generic_function(
        &mut scope,
        runtime,
        SETF_CLASS_NAME,
        ("CLASS-NAME", "%SETF-CLASS-NAME"),
        &["%NEW-VALUE", "%NAMED-CLASS"],
        "%SETF-CLASS-NAME-DEFAULT",
    )
}

type MethodDefinition = (&'static [&'static str], &'static str);
type GenericDefinition = (
    &'static str,
    &'static [&'static str],
    &'static [MethodDefinition],
);

fn initialize_method_protocol_generics(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let definitions: &[GenericDefinition] = &[
        (
            "ADD-METHOD",
            &["%GF", "%METHOD"],
            &[(
                &["STANDARD-GENERIC-FUNCTION", "METHOD"],
                "%ADD-METHOD-DEFAULT",
            )],
        ),
        (
            "REMOVE-METHOD",
            &["%GF", "%METHOD"],
            &[(
                &["STANDARD-GENERIC-FUNCTION", "T"],
                "%REMOVE-METHOD-DEFAULT",
            )],
        ),
        (
            "COMPUTE-APPLICABLE-METHODS",
            &["%GF", "%ARGS"],
            &[(
                &["STANDARD-GENERIC-FUNCTION", "T"],
                "%COMPUTE-APPLICABLE-METHODS-DEFAULT",
            )],
        ),
        (
            "MAKE-INSTANCES-OBSOLETE",
            &["%CLASS"],
            &[
                (&["SYMBOL"], "%MAKE-INSTANCES-OBSOLETE-DEFAULT"),
                (&["STANDARD-CLASS"], "%MAKE-INSTANCES-OBSOLETE-DEFAULT"),
            ],
        ),
        (
            "FIND-METHOD",
            &["%GF", "%QUALIFIERS", "%SPECIALIZERS"],
            &[(
                &["STANDARD-GENERIC-FUNCTION", "T", "T"],
                "%FIND-METHOD-DEFAULT",
            )],
        ),
        (
            "METHOD-QUALIFIERS",
            &["%METHOD"],
            &[(&["STANDARD-METHOD"], "%METHOD-QUALIFIERS-DEFAULT")],
        ),
        (
            "MAKE-INSTANCE",
            &["%CLASS"],
            &[
                (&["SYMBOL"], "%MAKE-INSTANCE-DEFAULT"),
                (&["STANDARD-CLASS"], "%MAKE-INSTANCE-DEFAULT"),
                (&["NCL-MOP::CONDITION-CLASS"], "%MAKE-INSTANCE-DEFAULT"),
            ],
        ),
        (
            "ALLOCATE-INSTANCE",
            &["%CLASS"],
            &[
                (&["STANDARD-CLASS"], "%ALLOCATE-INSTANCE-DEFAULT"),
                (&["STRUCTURE-CLASS"], "%ALLOCATE-INSTANCE-DEFAULT"),
            ],
        ),
        (
            "INITIALIZE-INSTANCE",
            &["%INSTANCE"],
            &[
                (&["STANDARD-OBJECT"], "%INITIALIZE-INSTANCE-DEFAULT"),
                (&["CONDITION"], "%INITIALIZE-INSTANCE-DEFAULT"),
            ],
        ),
        (
            "REINITIALIZE-INSTANCE",
            &["%INSTANCE"],
            &[
                (&["STANDARD-OBJECT"], "%REINITIALIZE-INSTANCE-DEFAULT"),
                (&["CONDITION"], "%REINITIALIZE-INSTANCE-DEFAULT"),
            ],
        ),
        (
            "SHARED-INITIALIZE",
            &["%INSTANCE", "%SLOTS"],
            &[
                (&["STANDARD-OBJECT", "T"], "%SHARED-INITIALIZE-DEFAULT"),
                (&["CONDITION", "T"], "%SHARED-INITIALIZE-DEFAULT"),
            ],
        ),
        (
            "CHANGE-CLASS",
            &["%INSTANCE", "%CLASS"],
            &[
                (&["T", "SYMBOL"], "%CHANGE-CLASS-DEFAULT"),
                (
                    &["STANDARD-OBJECT", "STANDARD-CLASS"],
                    "%CHANGE-CLASS-DEFAULT",
                ),
            ],
        ),
        (
            "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS",
            &["%PREVIOUS", "%CURRENT"],
            &[(
                &["STANDARD-OBJECT", "STANDARD-OBJECT"],
                "%UPDATE-DIFFERENT-CLASS-DEFAULT",
            )],
        ),
    ];
    for (name, parameters, methods) in definitions {
        let generic_name = scope.intern(runtime, COMMON_LISP, name)?;
        initialize_generic_function_with_specializers(
            scope,
            runtime,
            generic_name,
            parameters,
            methods,
        )?;
        if matches!(
            *name,
            "ADD-METHOD"
                | "REMOVE-METHOD"
                | "COMPUTE-APPLICABLE-METHODS"
                | "MAKE-INSTANCES-OBSOLETE"
                | "FIND-METHOD"
                | "METHOD-QUALIFIERS"
        ) {
            let mut lambda_list = scope.root_many(&[]);
            for parameter in *parameters {
                let symbol = scope.intern(runtime, NCL_MOP, parameter)?;
                super::dispatch_push_handle(scope, &mut lambda_list, symbol);
            }
            if *name == "FIND-METHOD" {
                let optional = scope.intern(runtime, COMMON_LISP, "&OPTIONAL")?;
                let errorp = scope.intern(runtime, NCL_MOP, "%ERRORP")?;
                super::dispatch_push_handle(scope, &mut lambda_list, optional);
                super::dispatch_push_handle(scope, &mut lambda_list, errorp);
            }
            let lambda_list = scope.make_list(runtime, &lambda_list)?;
            set_generic_lambda_list(scope, runtime, generic_name, lambda_list)?;
        }
    }
    Ok(())
}

/// Make `(SETF DOCUMENTATION)` a generic function. The registered writer
/// becomes its method on `T`, and the writer then calls the generic function.
///
/// # Errors
///
/// Returns an error when the writer is not registered, or the first allocation
/// or registration error.
pub fn register_setf_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let writer = runtime
        .function(ctx, "NCL-EXT", DOCUMENTATION_WRITER)
        .ok_or(ObjectError::UndefinedFunction)?;
    let implementation = runtime
        .builtin_implementation(ctx, FunctionObject::try_from(writer)?)
        .ok_or(ObjectError::UndefinedFunction)?;
    for (package, name, implementation) in [
        (
            BuiltinPackage::NclMop,
            "%DOCUMENTATION-SET-DEFAULT",
            implementation,
        ),
        (
            BuiltinPackage::NclExt,
            DOCUMENTATION_WRITER,
            BuiltinImplementation {
                function: write_documentation,
                ..implementation
            },
        ),
    ] {
        let identifier = BuiltinIdentifier::new(package, BuiltinName::new(name));
        runtime.register_builtin(ctx, identifier, implementation)?;
    }
    for (name, callback) in [
        (
            "%SETF-DOCUMENTATION",
            setf_documentation as ncl_object::RustBuiltin,
        ),
        ("%SETF-DOCUMENTATION-DEFAULT", set_documentation),
    ] {
        let registration = adapted_registration(
            BuiltinPackage::NclMop,
            name,
            SET_DOCUMENTATION_LAMBDA_LIST,
            callback,
        );
        runtime.register_builtin(ctx, registration.identifier, registration.implementation)?;
    }
    initialize_setf_generic_function(
        &mut Scope::new(ctx),
        runtime,
        SETF_DOCUMENTATION,
        ("DOCUMENTATION", "%SETF-DOCUMENTATION"),
        &["%NEW-VALUE", "%DOCUMENTED-OBJECT", "%DOCUMENTATION-TYPE"],
        "%SETF-DOCUMENTATION-DEFAULT",
    )
}

/// Install the `NCL-MOP` function `function` as the generic function
/// `(SETF base)`, which the symbol `proxy` holds.
fn initialize_setf_generic_function(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    (proxy_package, proxy): (&str, &str),
    (base, function): (&str, &str),
    parameters: &[&str],
    default_method: &str,
) -> Result<(), ObjectError> {
    let proxy = scope.intern(runtime, proxy_package, proxy)?;
    let base = scope.intern(runtime, COMMON_LISP, base)?;
    let function = scope.intern(runtime, NCL_MOP, function)?;
    let function = symbol_function(scope.context(), scope.get(function).as_word())?;
    let proxy_word = scope.get(proxy).as_word();
    scope.context_mut().write_object_slot(
        proxy_word,
        ncl_object::symbol_offset::FUNCTION,
        function,
    )?;
    initialize_generic_function(scope, runtime, proxy, parameters, &[("T", default_method)])?;
    let function = symbol_function(scope.context(), scope.get(proxy).as_word())?;
    let base = scope.get(base).as_word();
    runtime.set_setf_function(scope.context_mut(), base, function)
}

/// The arguments of a writer `(object... new-value)` in the order of its SETF
/// function `(new-value object...)`.
fn setf_function_arguments(args: &BuiltinArgs<'_>) -> Vec<Word> {
    let mut words = args.as_slice().to_vec();
    words.rotate_right(1);
    words
}

/// The arguments of a SETF function in the order of its writer.
fn writer_arguments(args: &BuiltinArgs<'_>) -> Vec<Word> {
    let mut words = args.as_slice().to_vec();
    words.rotate_left(1);
    words
}

fn make_load_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "MAKE-LOAD-FORM", args, values)
}

fn function_keywords(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "FUNCTION-KEYWORDS", args, values)
}

fn no_next_method(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_standard_generic_function(ctx, runtime, "NO-NEXT-METHOD", args, values)
}

fn setf_class_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_generic_function(ctx, runtime, SETF_CLASS_NAME, args.as_slice(), values)
}

fn setf_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    dispatch_generic_function(ctx, runtime, SETF_DOCUMENTATION, args.as_slice(), values)
}

/// `(%CLASS-NAME-SET class new-name)`, which a `(SETF (CLASS-NAME ...))` form
/// calls.
pub fn write_class_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let args = setf_function_arguments(args);
    dispatch_generic_function(ctx, runtime, SETF_CLASS_NAME, &args, values)
}

fn write_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let args = setf_function_arguments(args);
    dispatch_generic_function(ctx, runtime, SETF_DOCUMENTATION, &args, values)
}

fn set_class_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let args = writer_arguments(args);
    set_class_name_builtin(ctx, runtime, &BuiltinArgs::new(&args), values)
}

fn set_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let writer = runtime
        .function(ctx, NCL_MOP, "%DOCUMENTATION-SET-DEFAULT")
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(
        ctx,
        FunctionObject::try_from(writer)?,
        &writer_arguments(args),
    )
}

fn no_load_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    object: Handle<'ctx>,
) -> Result<ObjectError, ObjectError> {
    simple_error(scope, runtime, "No load form is defined for ~S.", &[object])
}

/// CLHS NO-NEXT-METHOD: the method on STANDARD-GENERIC-FUNCTION signals an
/// error.
fn missing_next_method(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let generic_function = scope.root(Local::from_word(args.required(0)?));
    let method = scope.root(Local::from_word(args.required(1)?));
    Err(simple_error(
        &mut scope,
        runtime,
        "The method ~S of ~S has no next method.",
        &[method, generic_function],
    )?)
}

/// CLHS MAKE-LOAD-FORM: the methods on STANDARD-OBJECT, STRUCTURE-OBJECT and
/// CONDITION signal an error.
fn object_load_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let object = scope.root(Local::from_word(args.required(0)?));
    Err(no_load_form(&mut scope, runtime, object)?)
}

/// CLHS MAKE-LOAD-FORM: a class with a proper name loads as a FIND-CLASS form,
/// and any other class signals an error.
fn class_load_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let class = scope.root(Local::from_word(args.required(0)?));
    let class_word = scope.get(class).as_word();
    let name = class_name_builtin(
        scope.context_mut(),
        runtime,
        &BuiltinArgs::new(&[class_word]),
        values,
    )?;
    let name = scope.root(Local::from_word(name));
    let name_word = scope.get(name).as_word();
    let is_symbol = name_word == Word::TRUE
        || matches!(
            classify_object(scope.context(), name_word),
            ObjectRef::Symbol(_)
        );
    let named = if is_symbol {
        lookup_class_designator(scope.context_mut(), runtime, name_word)?
    } else {
        None
    };
    if named != Some(scope.get(class).as_word()) {
        return Err(no_load_form(&mut scope, runtime, class)?);
    }
    let find_class = scope.intern(runtime, COMMON_LISP, "FIND-CLASS")?;
    let name = quoted(&mut scope, runtime, name)?;
    let form = make_form(&mut scope, runtime, &[find_class, name])?;
    Ok(scope.get(form).as_word())
}

/// CLHS FUNCTION-KEYWORDS: the explicit keywords of the method, and whether its
/// lambda list has `&ALLOW-OTHER-KEYS`.
fn method_keywords(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let method = scope.root(Local::from_word(args.required(0)?));
    let entry = method_entry(&mut scope, method)?;
    let fields = dispatch_list_to_handles(&mut scope, entry)?;
    let lambda_list = *fields.as_slice().get(6).ok_or(ObjectError::Layout)?;
    // The first methods of a generic function have T here: they take no keywords.
    let parameters = if scope.get(lambda_list).as_word() == Word::TRUE {
        scope.root_many(&[])
    } else {
        dispatch_list_to_handles(&mut scope, lambda_list)?
    };
    let [key, allow_other_keys, aux] = intern_names(
        &mut scope,
        runtime,
        [
            (COMMON_LISP, "&KEY"),
            (COMMON_LISP, "&ALLOW-OTHER-KEYS"),
            (COMMON_LISP, "&AUX"),
        ],
    )?;
    let mut keywords = scope.root_many(&[]);
    let mut is_open = false;
    let mut in_keywords = false;
    for parameter in parameters.iter().copied() {
        let word = scope.get(parameter).as_word();
        if word == scope.get(aux).as_word() {
            break;
        } else if word == scope.get(allow_other_keys).as_word() {
            is_open = true;
        } else if word == scope.get(key).as_word() {
            in_keywords = true;
        } else if in_keywords {
            let keyword = parameter_keyword(&mut scope, runtime, word)?;
            keywords.push(&mut scope, Local::from_word(keyword));
        }
    }
    let keywords = scope.make_list(runtime, &keywords)?;
    let keywords = scope.get(keywords).as_word();
    values.set(&[keywords, if is_open { Word::TRUE } else { Word::NIL }]);
    Ok(keywords)
}

/// The keyword of a `&KEY` parameter: `var`, `(var ...)` or `((keyword var) ...)`.
fn parameter_keyword(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    parameter: Word,
) -> Result<Word, ObjectError> {
    let first = |scope: &Scope<'_>, word: Word| {
        form_elements(scope.context(), word)?
            .first()
            .copied()
            .ok_or(ObjectError::TypeError)
    };
    let mut variable = parameter;
    if parameter.is_cons() {
        variable = first(scope, parameter)?;
        if variable.is_cons() {
            return first(scope, variable);
        }
    }
    let name = symbol_name_string(scope.context(), variable)?;
    let keyword = scope.intern(runtime, "KEYWORD", &name)?;
    Ok(scope.get(keyword).as_word())
}
