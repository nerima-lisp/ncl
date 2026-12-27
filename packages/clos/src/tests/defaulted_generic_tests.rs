use super::*;
use crate::register;

#[test]
fn clos_registers_without_a_condition_hierarchy() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    assert!(runtime.class(&mut ctx, "CONDITION").is_none());
    register(&runtime, &mut ctx)?;
    assert!(runtime.class(&mut ctx, "CONDITION").is_none());
    assert!(
        runtime
            .class(&mut ctx, "STANDARD-GENERIC-FUNCTION")
            .is_some()
    );
    Ok(())
}

#[test]
fn default_methods_reject_missing_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    for words in [&[Word::NIL][..], &[Word::NIL, Word::NIL][..]] {
        let result = slot_unbound_default_method_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(words),
            &mut MultipleValues::new(),
        );
        assert!(result.is_err());
    }
    let result = no_applicable_method_default_method_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[Word::NIL, Word::NIL]),
        &mut MultipleValues::new(),
    );
    assert!(result.is_err());
    Ok(())
}

#[test]
fn defaulted_generic_functions_require_their_registered_builtins() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register_method_combination_packages(&mut ctx, &runtime)?;
    assert!(initialize_defaulted_generic_functions(&mut ctx, &runtime).is_err());
    Ok(())
}

#[test]
fn startup_registration_rejects_invalid_method_descriptions() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, COMMON_LISP, "MAKE-INSTANCE")?;
    let function = symbol_function(scope.context(), scope.get(name).as_word())?;
    let function: Handle<'_, Word> = scope.root(Local::from_word(function));
    for methods in [
        &[(&["SYMBOL", "T"][..], "%MAKE-INSTANCE-DEFAULT")][..],
        &[(&["NCL-NO-SUCH-CLASS"][..], "%MAKE-INSTANCE-DEFAULT")][..],
        &[(&["SYMBOL"][..], "%NCL-NO-SUCH-DEFAULT")][..],
    ] {
        assert!(
            initialize_generic_function_with_specializers(
                &mut scope,
                &runtime,
                name,
                &["%CLASS"],
                methods,
            )
            .is_err()
        );
        assert_eq!(
            symbol_function(scope.context(), scope.get(name).as_word())?,
            scope.get(function).as_word(),
        );
    }
    Ok(())
}
