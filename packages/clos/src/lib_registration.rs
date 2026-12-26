#[derive(Clone, Copy)]
struct Registration {
    identifier: BuiltinIdentifier,
    implementation: BuiltinImplementation,
}

#[derive(Clone, Copy)]
struct DirectBuiltin {
    package: BuiltinPackage,
    name: BuiltinName,
    arity: BuiltinArity,
    callback: ncl_object::RustBuiltin,
}

const STRUCTURE_REST: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("SLOT"),
    ty: ncl_object::ParameterType::Any,
};
fn direct_registration(
    package: BuiltinPackage,
    name: &'static str,
    arity: BuiltinArity,
    callback: ncl_object::RustBuiltin,
) -> Registration {
    Registration {
        identifier: BuiltinIdentifier::new(package, BuiltinName::new(name)),
        implementation: BuiltinImplementation::direct(descriptor(arity), callback),
    }
}

const DIRECT_BUILTINS: [DirectBuiltin; 28] = [
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-DEFINE-CLASS"),
        arity: BuiltinArity::Three,
        callback: define_class_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-SET-DEFAULT-INITARGS"),
        arity: BuiltinArity::Two,
        callback: set_default_initargs_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("ADD-METHOD"),
        arity: BuiltinArity::Two,
        callback: add_method_generic,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("REMOVE-METHOD"),
        arity: BuiltinArity::Two,
        callback: remove_method_generic,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("COMPUTE-APPLICABLE-METHODS"),
        arity: BuiltinArity::Two,
        callback: compute_applicable_methods_generic,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("MAKE-INSTANCES-OBSOLETE"),
        arity: BuiltinArity::One,
        callback: make_instances_obsolete_generic,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLASS-NAME-SET"),
        arity: BuiltinArity::Two,
        callback: lib_standard_generics::write_class_name,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("CLASS-OF"),
        arity: BuiltinArity::One,
        callback: class_of_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("SLOT-BOUNDP"),
        arity: BuiltinArity::Two,
        callback: slot_boundp_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("SLOT-EXISTS-P"),
        arity: BuiltinArity::Two,
        callback: slot_exists_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("SLOT-MAKUNBOUND"),
        arity: BuiltinArity::Two,
        callback: slot_makunbound_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("SLOT-VALUE"),
        arity: BuiltinArity::Two,
        callback: slot_value_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("SLOT-VALUE-SET"),
        arity: BuiltinArity::Three,
        callback: slot_set_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%STRUCTURE-REF"),
        arity: BuiltinArity::Three,
        callback: structure_ref_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%STRUCTURE-SET"),
        arity: BuiltinArity::Four,
        callback: structure_set_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%STRUCTURE-P"),
        arity: BuiltinArity::Two,
        callback: structure_predicate_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("COPY-STRUCTURE"),
        arity: BuiltinArity::One,
        callback: structure_copy_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-NAME-STRUCTURE-CLASS"),
        arity: BuiltinArity::Two,
        callback: name_structure_class_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-DEFINE-GENERIC"),
        arity: BuiltinArity::Two,
        callback: clos_define_generic_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-REDEFINE-GENERIC"),
        arity: BuiltinArity::Two,
        callback: clos_redefine_generic_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-GENERIC-FUNCTION-REGISTERED-P"),
        arity: BuiltinArity::One,
        callback: clos_generic_function_registered_p_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-DEFINITION-ERROR"),
        arity: BuiltinArity::One,
        callback: definition_program_error_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-SET-INITFUNCTION"),
        arity: BuiltinArity::Three,
        callback: set_initfunction_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-ADD-METHOD"),
        arity: BuiltinArity::Three,
        callback: clos_add_method_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-DISPATCH"),
        arity: BuiltinArity::Two,
        callback: clos_dispatch_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("%CLOS-NEXT-METHOD-P"),
        arity: BuiltinArity::One,
        callback: clos_next_method_p_builtin,
    },
    DirectBuiltin {
        package: BuiltinPackage::CommonLisp,
        name: BuiltinName::new("METHOD-QUALIFIERS"),
        arity: BuiltinArity::One,
        callback: method_qualifiers_generic,
    },
    DirectBuiltin {
        package: BuiltinPackage::NclMop,
        name: BuiltinName::new("CLASS-NAME"),
        arity: BuiltinArity::One,
        callback: class_name_builtin,
    },
];

const ENVIRONMENT: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ENVIRONMENT"),
    ty: ncl_object::ParameterType::Any,
};
const FIND_CLASS_OPTIONAL: &[ncl_object::Parameter] = &[ERRORP_ARGUMENT, ENVIRONMENT];
const FIND_CLASS_SET_ARGUMENTS: &[ncl_object::Parameter] = &[ARGUMENT, ARGUMENT];
const TYPEP_OPTIONAL: &[ncl_object::Parameter] = &[ENVIRONMENT];

macro_rules! standard_generic_entry {
    ($function:ident, $name:literal) => {
        fn $function(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            let leading = match $name {
                "MAKE-INSTANCE" | "ALLOCATE-INSTANCE" | "INITIALIZE-INSTANCE" | "REINITIALIZE-INSTANCE" => Some(1),
                "SHARED-INITIALIZE" | "CHANGE-CLASS" | "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS" => Some(2),
                _ => None,
            };
            if let Some(leading) = leading
                && !args.as_slice().len().saturating_sub(leading).is_multiple_of(2)
            {
                ctx.set_pending_lisp_error(ncl_object::LispError::ProgramError(ncl_object::ProgramError::OddKeywordArguments));
                return Err(ObjectError::TypeError);
            }
            if let Some(result) = call_internal_initialization(ctx, runtime, $name, args, values)? {
                return Ok(result);
            }
            let default = match $name {
                "MAKE-INSTANCE" => Some("%MAKE-INSTANCE-DEFAULT"),
                "ALLOCATE-INSTANCE" => Some("%ALLOCATE-INSTANCE-DEFAULT"),
                "INITIALIZE-INSTANCE" => Some("%INITIALIZE-INSTANCE-DEFAULT"),
                "SHARED-INITIALIZE" => Some("%SHARED-INITIALIZE-DEFAULT"),
                _ => None,
            };
            if let Some(default) = default
                && let Some(result) = dispatch_cached_initialization(ctx, runtime, $name, default, args, values)?
            {
                return Ok(result);
            }
            lib_method_combination_registration::dispatch_standard_generic_function(
                ctx, runtime, $name, args, values,
            )
        }
    };
}

fn call_internal_initialization(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Option<Word>, ObjectError> {
    if !matches!(name, "MAKE-INSTANCE" | "INITIALIZE-INSTANCE" | "REINITIALIZE-INSTANCE" | "SHARED-INITIALIZE") {
        return Ok(None);
    }
    let mut scope = Scope::new(ctx);
    let rooted = root_words(&mut scope, args.as_slice());
    let first = scope.get(*rooted.as_slice().first().ok_or(ObjectError::TypeError)?).as_word();
    let class = if name == "MAKE-INSTANCE" {
        first
    } else if matches!(classify_object(scope.context(), first), ObjectRef::Instance(_)) {
        instance_class(scope.context(), Instance::from_word(first))?
    } else {
        return Ok(None);
    };
    if !matches!(classify_object(scope.context(), class), ObjectRef::SimpleVector(_))
        || simple_vector_length(scope.context(), class)? <= CLASS_KIND
        || simple_vector_ref(scope.context(), class, CLASS_KIND)? != Word::fixnum(0)
        || !has_class_identity(scope.context_mut(), runtime, class)?
        || !mop::class_is_instantiable(scope.context(), class)?
    {
        return Ok(None);
    }
    let class_name = simple_vector_ref(scope.context(), class, CLASS_NAME)?;
    if matches!(classify_object(scope.context(), class_name), ObjectRef::Symbol(_) | ObjectRef::String(_)) {
        return Ok(None);
    }
    let descriptor = initialization::builtin_descriptors().iter().find(|entry| entry.name.as_str() == name).ok_or(ObjectError::Layout)?;
    let words = handle_words(&scope, &rooted);
    (descriptor.callback)(scope.context_mut(), runtime, &BuiltinArgs::new(&words), values).map(Some)
}

standard_generic_entry!(add_method_generic, "ADD-METHOD");
standard_generic_entry!(remove_method_generic, "REMOVE-METHOD");
standard_generic_entry!(compute_applicable_methods_generic, "COMPUTE-APPLICABLE-METHODS");
standard_generic_entry!(make_instances_obsolete_generic, "MAKE-INSTANCES-OBSOLETE");
standard_generic_entry!(method_qualifiers_generic, "METHOD-QUALIFIERS");
standard_generic_entry!(find_method_generic, "FIND-METHOD");
standard_generic_entry!(make_instance_generic, "MAKE-INSTANCE");
standard_generic_entry!(allocate_instance_generic, "ALLOCATE-INSTANCE");
standard_generic_entry!(initialize_instance_generic, "INITIALIZE-INSTANCE");
standard_generic_entry!(reinitialize_instance_generic, "REINITIALIZE-INSTANCE");
standard_generic_entry!(shared_initialize_generic, "SHARED-INITIALIZE");
standard_generic_entry!(change_class_generic, "CHANGE-CLASS");
standard_generic_entry!(update_different_class_generic, "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS");

fn make_instance_alias(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let arguments = root_words(&mut scope, args.as_slice());
    let name = scope.intern(runtime, COMMON_LISP, "MAKE-INSTANCE")?;
    let function = symbol_function(scope.context(), scope.get(name).as_word())?;
    let function = scope.root(Local::from_word(function));
    let result = scope.call_function(runtime, function, &arguments, &mut BuiltinFunctionCaller, values)?;
    Ok(scope.get(result).as_word())
}

fn initialization_generic(name: &str) -> Option<(&'static str, ncl_object::RustBuiltin)> {
    match name {
        "MAKE-INSTANCE" => Some(("%MAKE-INSTANCE-DEFAULT", make_instance_generic)),
        "INITIALIZE-INSTANCE" => Some(("%INITIALIZE-INSTANCE-DEFAULT", initialize_instance_generic)),
        "REINITIALIZE-INSTANCE" => Some(("%REINITIALIZE-INSTANCE-DEFAULT", reinitialize_instance_generic)),
        "SHARED-INITIALIZE" => Some(("%SHARED-INITIALIZE-DEFAULT", shared_initialize_generic)),
        "CHANGE-CLASS" => Some(("%CHANGE-CLASS-DEFAULT", change_class_generic)),
        "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS" => Some(("%UPDATE-DIFFERENT-CLASS-DEFAULT", update_different_class_generic)),
        _ => None,
    }
}

fn builtin_manifest() -> Vec<Registration> {
    let mut registrations = DIRECT_BUILTINS
        .iter()
        .map(|builtin| {
            direct_registration(
                builtin.package,
                builtin.name.as_str(),
                builtin.arity,
                builtin.callback,
            )
        })
        .collect::<Vec<_>>();
    for (name, arity, callback) in [
        ("%ADD-METHOD-DEFAULT", BuiltinArity::Two, add_method_builtin as ncl_object::RustBuiltin),
        ("%REMOVE-METHOD-DEFAULT", BuiltinArity::Two, remove_method_builtin),
        ("%COMPUTE-APPLICABLE-METHODS-DEFAULT", BuiltinArity::Two, compute_applicable_methods_builtin),
        ("%MAKE-INSTANCES-OBSOLETE-DEFAULT", BuiltinArity::One, make_instances_obsolete_builtin),
        ("%METHOD-QUALIFIERS-DEFAULT", BuiltinArity::One, mop::method_qualifiers_builtin),
    ] {
        registrations.push(direct_registration(BuiltinPackage::NclMop, name, arity, callback));
    }
    registrations.extend(
        mop::builtin_descriptors()
            .iter()
            .map(|descriptor| Registration {
                identifier: BuiltinIdentifier::new(descriptor.package, descriptor.name),
                implementation: mop::implementation(*descriptor),
            }),
    );
    for descriptor in initialization::builtin_descriptors() {
        let implementation = initialization::implementation(*descriptor);
        if let Some((default, callback)) = initialization_generic(descriptor.name.as_str()) {
            registrations.push(Registration {
                identifier: BuiltinIdentifier::new(BuiltinPackage::NclMop, BuiltinName::new(default)),
                implementation,
            });
            registrations.push(Registration {
                identifier: BuiltinIdentifier::new(descriptor.package, descriptor.name),
                implementation: BuiltinImplementation::adapted(descriptor.builtin, callback, |args| Ok(args.as_slice().to_vec())),
            });
            if descriptor.name.as_str() == "MAKE-INSTANCE" {
                registrations.push(Registration {
                    identifier: BuiltinIdentifier::new(BuiltinPackage::NclMop, descriptor.name),
                    implementation: BuiltinImplementation::adapted(descriptor.builtin, make_instance_alias, |args| Ok(args.as_slice().to_vec())),
                });
            }
            continue;
        }
        registrations.push(Registration {
            identifier: BuiltinIdentifier::new(descriptor.package, descriptor.name),
            implementation,
        });
        for package in descriptor.aliases {
            registrations.push(Registration {
                identifier: BuiltinIdentifier::new(*package, descriptor.name),
                implementation,
            });
        }
    }
    registrations.extend(lib_method_combination_eval::registrations());
    registrations.extend(generic_method_registrations());
    registrations.extend(lib_standard_generics::registrations());
    registrations.extend(lib_instance_update::registrations());
    registrations.extend(macro_registrations());
    for (name, required, optional, callback) in [
        ("FIND-CLASS", ARGS_1, FIND_CLASS_OPTIONAL, find_class_builtin as ncl_object::RustBuiltin),
        ("TYPEP", ARGS_2, TYPEP_OPTIONAL, typep_builtin as ncl_object::RustBuiltin),
        ("%CLOS-CALL-NEXT-METHOD", ARGS_2, ARGS_1, clos_call_next_method_builtin),
    ] {
        registrations.push(Registration {
            identifier: BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
            implementation: BuiltinImplementation::adapted(
                Builtin {
                    lambda_list: LambdaList::with_optional(required, optional),
                    convention: ncl_object::BuiltinConvention::Adapted,
                },
                callback,
                |args| Ok(args.as_slice().to_vec()),
            ),
        });
    }
    registrations.extend(object_protocol_registrations());
    registrations.push(Registration {
        identifier: BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("%FIND-CLASS-SET"),
        ),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(FIND_CLASS_SET_ARGUMENTS, ENVIRONMENT),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            set_find_class_builtin,
            |args| Ok(args.as_slice().to_vec()),
        ),
    });
    registrations.push(Registration {
        identifier: BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("FIND-METHOD"),
        ),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_optional(FIND_METHOD_ARGUMENTS, &[ERRORP_ARGUMENT]),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            find_method_generic,
            |args| Ok(args.as_slice().to_vec()),
        ),
    });
    registrations.push(Registration {
        identifier: BuiltinIdentifier::new(
            BuiltinPackage::NclMop,
            BuiltinName::new("%FIND-METHOD-DEFAULT"),
        ),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_optional(FIND_METHOD_ARGUMENTS, &[ERRORP_ARGUMENT]),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            find_method_builtin,
            |args| Ok(args.as_slice().to_vec()),
        ),
    });
    registrations.push(Registration {
        identifier: BuiltinIdentifier::new(
            BuiltinPackage::CommonLisp,
            BuiltinName::new("%STRUCTURE-MAKE"),
        ),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(&[MACRO_FORM], STRUCTURE_REST),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            structure_make_builtin,
            |args| Ok(args.as_slice().to_vec()),
        ),
    });
    registrations
}

/// Every callable installed by the CLOS production registration path.
#[must_use]
pub fn production_function_names() -> Vec<BuiltinIdentifier> {
    builtin_manifest()
        .into_iter()
        .map(|registration| registration.identifier)
        .collect()
}

fn register_classes(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let package = runtime.ensure_package(ctx, COMMON_LISP)?;
    for definition in CLASS_DEFINITIONS {
        Package::from_word(package).intern(ctx, runtime, definition.name.as_str())?;
    }
    for definition in CLASS_DEFINITIONS.iter().copied() {
        let must_install = matches!(definition.name.as_str(), "T" | "NULL");
        // The ownership table and `ncl-types` register placeholders before
        // this crate runs. Neither `Word::UNBOUND` nor `Word::fixnum(1)` is a
        // class descriptor, so both must count as not installed.
        if must_install || !is_installed_class(ctx, runtime, definition.name.as_str()) {
            install_typed_class(
                ctx,
                runtime,
                definition.name,
                definition.superclass,
                definition.secondary_superclass,
                definition.kind,
            )?;
        }
    }
    install_condition_metaclass(ctx, runtime)
}

/// The registry key of the class of condition classes, the one that FIND-CLASS
/// looks up for the symbol `NCL-MOP::CONDITION-CLASS`.
const CONDITION_CLASS_KEY: &str = "NCL-MOP::CONDITION-CLASS";

/// Condition classes have a metaclass of their own. CLHS 4.3.1 makes
/// STANDARD-OBJECT a superclass of every STANDARD-CLASS instance, which the
/// class precedence lists of conditions do not name, and BUILT-IN-CLASS forbids
/// SLOT-VALUE.
fn install_condition_metaclass(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.intern(runtime, NCL_MOP, "CONDITION-CLASS")?;
    let superclass = runtime
        .class(scope.context_mut(), "CLASS")
        .ok_or(ObjectError::Layout)?;
    let name = scope.get(name).as_word();
    let class = make_class(
        scope.context_mut(),
        runtime,
        name,
        superclass,
        Word::NIL,
        ClassKind::Standard.word(),
    )?;
    runtime.define_class(scope.context_mut(), CONDITION_CLASS_KEY, class)
}

/// Whether `name` already names a *real* (non-placeholder) class.
fn is_installed_class(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> bool {
    matches!(runtime.class(ctx, name), Some(word) if word != Word::UNBOUND && word != Word::fixnum(1)) // check-added-lines: allow(unbound) ownership-table placeholder
}

fn install_typed_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: BuiltinName,
    superclass: Option<BuiltinName>,
    secondary_superclass: Option<BuiltinName>,
    kind: ClassKind,
) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let name_word = scope.make_string(runtime, &name.as_str().chars().collect::<Vec<_>>())?;
    // A superclass may exist only as the ownership table's `Word::UNBOUND`
    // placeholder (see `is_installed_class`); treat that the same as "not
    // registered yet" rather than passing the sentinel through as if it
    // were a real superclass object.
    let mut supers = scope.root_many(&[]);
    for parent in superclass.into_iter().chain(secondary_superclass) {
        if let Some(word) = runtime
            .class(scope.context_mut(), parent.as_str())
            // check-added-lines: allow(unbound) absent classes use this marker
            .filter(|word| *word != Word::UNBOUND && *word != Word::fixnum(1))
        {
            supers.push(&mut scope, Local::from_word(word));
        }
    }
    let superclass = match supers.len() {
        0 => scope.root(Local::from_word(Word::NIL)),
        1 => {
            let parent_handle = *supers.as_slice().first().ok_or(ObjectError::Layout)?;
            let parent = scope.get(parent_handle).as_word();
            scope.root(Local::from_word(parent))
        }
        2.. => scope.make_list(runtime, &supers)?,
    };
    let name_word = scope.get(name_word).as_word();
    let superclass_word = scope.get(superclass).as_word();
    let class = make_class(
        scope.context_mut(),
        runtime,
        name_word,
        superclass_word,
        Word::NIL,
        kind.word(),
    )?;
    runtime.define_class(scope.context_mut(), name.as_str(), class)
}

/// Register the typed CLOS class and builtin tables.
///
/// # Errors
///
/// Returns the first object allocation, package, or builtin registration error.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    register_method_combination_packages(&mut ctx, runtime)?;
    class_generation_cell(&mut Scope::new(&mut ctx), runtime)?;
    mop_names::register(&mut ctx, runtime)?;
    register_classes(&mut ctx, runtime)?;
    ncl_conditions::wire_condition_root_to_t(&mut ctx, runtime)?;
    for registration in builtin_manifest() {
        runtime.register_builtin(
            &mut ctx,
            registration.identifier,
            registration.implementation,
        )?;
    }
    register_setf_writers(&mut ctx, runtime)?;
    initialize_defaulted_generic_functions(&mut ctx, runtime)?;
    lib_standard_generics::initialize(&mut ctx, runtime)?;
    lib_instance_update::initialize(&mut ctx, runtime)?;
    Ok(())
}
