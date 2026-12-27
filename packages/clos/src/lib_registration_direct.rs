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
