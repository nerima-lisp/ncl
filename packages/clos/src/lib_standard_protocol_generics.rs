type MethodDefinition = (&'static [&'static str], &'static str);
type GenericDefinition = (
    &'static str,
    &'static [&'static str],
    &'static [MethodDefinition],
);

const PROTOCOL_GENERIC_DEFINITIONS: &[GenericDefinition] = &[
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

fn initialize_method_protocol_generics(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let has_condition = runtime.class(scope.context_mut(), "CONDITION")
        .is_some_and(|class| !class.is_unbound() && class != Word::fixnum(1));
    for (name, parameters, methods) in PROTOCOL_GENERIC_DEFINITIONS {
        let generic_name = scope.intern(runtime, COMMON_LISP, name)?;
        let methods = methods.iter().copied()
            .filter(|(classes, _)| has_condition
                || !matches!(*name, "INITIALIZE-INSTANCE" | "REINITIALIZE-INSTANCE" | "SHARED-INITIALIZE")
                || classes.first() != Some(&"CONDITION"))
            .collect::<Vec<_>>();
        initialize_generic_function_with_specializers(
            scope,
            runtime,
            generic_name,
            parameters,
            &methods,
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
