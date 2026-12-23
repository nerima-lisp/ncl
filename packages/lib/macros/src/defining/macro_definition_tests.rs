use super::*;

#[test]
fn compiler_macro_environment_validation_and_dotted_tail() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let marker = symbol(&mut ctx, &runtime, "&ENVIRONMENT")?;
    let environment = symbol(&mut ctx, &runtime, "ENVIRONMENT-VARIABLE")?;
    let argument = symbol(&mut ctx, &runtime, "ARGUMENT")?;
    for pattern in [
        list(&mut ctx, &runtime, &[marker])?,
        list(
            &mut ctx,
            &runtime,
            &[marker, environment, marker, environment],
        )?,
    ] {
        assert_eq!(
            strip_environment(&mut ctx, &runtime, &mut vec![pattern], 0),
            Err(ObjectError::TypeError)
        );
    }
    let tail = ncl_object::make_cons(&mut ctx, &runtime, marker, ncl_object::Word::NIL)?;
    let dotted = ncl_object::make_cons(&mut ctx, &runtime, argument, tail)?;
    assert_eq!(
        strip_environment(&mut ctx, &runtime, &mut vec![dotted], 0),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        strip_environment(&mut ctx, &runtime, &mut vec![], 0),
        Err(ObjectError::TypeError)
    );
    let pattern_with_environment = list(
        &mut ctx,
        &runtime,
        &[argument, marker, environment, argument],
    )?;
    let (captured, remaining) =
        strip_environment(&mut ctx, &runtime, &mut vec![pattern_with_environment], 0)?;
    assert_eq!(captured, Some(environment));
    assert_eq!(car(&ctx, remaining)?, argument);
    let rest = cdr(&ctx, remaining)?;
    assert_eq!(car(&ctx, rest)?, argument);
    assert_eq!(cdr(&ctx, rest)?, Word::NIL);
    let valid_tail = ncl_object::make_cons(&mut ctx, &runtime, argument, environment)?;
    let (captured, pattern) = strip_environment(&mut ctx, &runtime, &mut vec![valid_tail], 0)?;
    assert_eq!(captured, None);
    assert_eq!(car(&ctx, pattern)?, argument);
    assert_eq!(cdr(&ctx, pattern)?, environment);
    Ok(())
}

#[test]
fn compiler_macro_helpers_propagate_unregistered_context_errors() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    assert!(
        finish_function_definition(
            &mut ctx,
            &runtime,
            Word::NIL,
            "COMPILER-MACRO-FUNCTION",
            Word::NIL
        )
        .is_err()
    );
    assert!(strip_environment(&mut ctx, &runtime, &mut vec![Word::NIL], 0).is_err());
    assert!(
        macro_function_lambda(
            &mut ctx,
            &runtime,
            Word::NIL,
            Word::NIL,
            &[],
            MacroParameters::Form
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn compiler_macro_without_environment_gets_two_parameters() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = symbol(&mut ctx, &runtime, "NO-ENVIRONMENT")?;
    let lambda = macro_function_lambda_impl(
        &mut ctx,
        &runtime,
        name,
        Word::NIL,
        &[],
        MacroParameters::CompilerMacro,
    )?;
    assert_eq!(car(&ctx, lambda)?, symbol(&mut ctx, &runtime, "LAMBDA")?);
    let parameters = car(&ctx, cdr(&ctx, lambda)?)?;
    let whole = car(&ctx, parameters)?;
    let rest = cdr(&ctx, parameters)?;
    let environment = car(&ctx, rest)?;
    assert_eq!(ncl_object::symbol_package(&ctx, whole)?, Word::NIL);
    assert_eq!(ncl_object::symbol_package(&ctx, environment)?, Word::NIL);
    assert_ne!(whole, environment);
    assert_eq!(cdr(&ctx, rest)?, Word::NIL);
    Ok(())
}

#[test]
fn leading_whole_requires_a_variable_and_preserves_the_remaining_pattern() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let whole = symbol(&mut ctx, &runtime, "&WHOLE")?;
    let variable = symbol(&mut ctx, &runtime, "WHOLE-VARIABLE")?;
    let argument = symbol(&mut ctx, &runtime, "ARGUMENT")?;
    let missing = list(&mut ctx, &runtime, &[whole])?;
    assert_eq!(
        strip_leading_whole(&mut ctx, &runtime, missing),
        Err(ObjectError::TypeError)
    );
    let pattern = list(&mut ctx, &runtime, &[whole, variable, argument])?;
    let (captured, remaining) = strip_leading_whole(&mut ctx, &runtime, pattern)?;
    assert_eq!(captured, Some(variable));
    assert_eq!(car(&ctx, remaining)?, argument);
    assert_eq!(cdr(&ctx, remaining)?, Word::NIL);
    assert_eq!(
        strip_leading_whole(&mut ctx, &runtime, Word::NIL)?,
        (None, Word::NIL)
    );
    Ok(())
}

#[test]
fn malformed_macro_pattern_propagates_destructuring_error() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = symbol(&mut ctx, &runtime, "BAD-PATTERN")?;
    let misplaced = symbol(&mut ctx, &runtime, "&ALLOW-OTHER-KEYS")?;
    let pattern = list(&mut ctx, &runtime, &[misplaced])?;
    for parameters in [
        MacroParameters::Form,
        MacroParameters::FormAndEnvironment,
        MacroParameters::CompilerMacro,
    ] {
        assert_eq!(
            macro_function_lambda_impl(&mut ctx, &runtime, name, pattern, &[], parameters),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn function_definition_propagates_locked_accessor_package() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let _ = symbol(&mut ctx, &runtime, "FUNCTION")?;
    let package = runtime.ensure_package(&mut ctx, "LOCKED-ACCESSOR")?;
    ncl_object::Package::from_word(package).set_locked(&mut ctx, true)?;
    assert_eq!(
        finish_function_definition(
            &mut ctx,
            &runtime,
            Word::NIL,
            "LOCKED-ACCESSOR::ACCESSOR",
            Word::NIL
        ),
        Err(ObjectError::TypeError)
    );
    assert!(matches!(
        ctx.take_pending_runtime_errors().lisp,
        Some(ncl_object::LispError::PackageError(
            ncl_object::PackageError::Locked
        ))
    ));
    Ok(())
}

#[test]
fn injected_allocation_failure_is_one_shot_after_successes() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.thread_access().set_fail_allocation_after_for_test(2)?;
    assert_eq!(
        ncl_object::allocate(&mut ctx, &runtime, 0x7f, usize::MAX),
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::InvalidSize
        ))
    );
    for _ in 0..2 {
        assert!(ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL)?.is_cons());
    }
    assert_eq!(
        ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL),
        Err(ObjectError::Storage(
            ncl_object::StorageCondition::CapacityExceeded
        ))
    );
    assert!(ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::NIL)?.is_cons());
    Ok(())
}

fn sweep_injected_failure(parameters: Option<MacroParameters>) -> Result<()> {
    for count in 0..512 {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let name = symbol(&mut ctx, &runtime, "FAILURE-SWEEP")?;
        let whole = symbol(&mut ctx, &runtime, "&WHOLE")?;
        let variable = symbol(&mut ctx, &runtime, "WHOLE-VARIABLE")?;
        let pattern = list(&mut ctx, &runtime, &[whole, variable])?;
        let success = ncl_object::with_roots(&mut ctx, &[name, pattern], |ctx, roots| {
            let attempt = |ctx: &mut ThreadContext| {
                let name = roots.first().ok_or(ObjectError::Layout)?.get();
                if let Some(parameters) = parameters {
                    macro_function_lambda_impl(
                        ctx,
                        &runtime,
                        name,
                        roots.get(1).ok_or(ObjectError::Layout)?.get(),
                        &[],
                        parameters,
                    )
                } else {
                    finish_function_definition(ctx, &runtime, name, "MACRO-FUNCTION", Word::NIL)
                }
            };
            ctx.thread_access()
                .set_fail_allocation_after_for_test(count)?;
            let result = attempt(ctx);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            match result {
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    Ok(false)
                }
                Ok(value) => {
                    assert!(value.is_cons());
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        })?;
        if success {
            assert!(count > 0);
            return Ok(());
        }
    }
    Err(ObjectError::Layout)
}

#[test]
fn function_definition_propagates_each_injected_allocation_failure() -> Result<()> {
    sweep_injected_failure(None)
}

#[test]
fn compiler_macro_propagates_each_injected_allocation_failure() -> Result<()> {
    sweep_injected_failure(Some(MacroParameters::CompilerMacro))
}

#[test]
fn ordinary_macro_propagates_each_injected_allocation_failure() -> Result<()> {
    sweep_injected_failure(Some(MacroParameters::FormAndEnvironment))
}
