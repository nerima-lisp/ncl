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
    assert!(macro_function_lambda(&mut ctx, &runtime, Word::NIL, Word::NIL, &[]).is_err());
    Ok(())
}

#[test]
fn compiler_macro_without_environment_gets_two_parameters() -> Result<()> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = symbol(&mut ctx, &runtime, "NO-ENVIRONMENT")?;
    let lambda = macro_function_lambda_impl(&mut ctx, &runtime, name, Word::NIL, &[], true)?;
    assert_eq!(car(&ctx, lambda)?, symbol(&mut ctx, &runtime, "LAMBDA")?);
    let parameters = car(&ctx, cdr(&ctx, lambda)?)?;
    assert_ne!(car(&ctx, parameters)?, Word::NIL);
    let rest = cdr(&ctx, parameters)?;
    assert_ne!(car(&ctx, rest)?, Word::NIL);
    assert_eq!(cdr(&ctx, rest)?, Word::NIL);
    Ok(())
}
