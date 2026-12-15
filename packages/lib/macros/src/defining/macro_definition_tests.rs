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
    let aux = symbol(&mut ctx, &runtime, "&AUX")?;
    let pattern = list(&mut ctx, &runtime, &[aux])?;
    for compiler_macro in [false, true] {
        assert_eq!(
            macro_function_lambda_impl(&mut ctx, &runtime, name, pattern, &[], compiler_macro),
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

fn sweep_allocation_failures(compiler_macro: bool) -> Result<()> {
    let runtime = Runtime::with_config(ncl_sys::HeapConfig {
        dynamic_space_size: 2 * 1024 * 1024,
        ..ncl_sys::HeapConfig::default()
    })?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let name = symbol(&mut ctx, &runtime, "SWEEP-MACRO")?;
    let whole = symbol(&mut ctx, &runtime, "&WHOLE")?;
    let variable = symbol(&mut ctx, &runtime, "SWEEP-WHOLE")?;
    let pattern = list(&mut ctx, &runtime, &[whole, variable])?;
    let mut initial = vec![Word::NIL; 32_768];
    *initial.first_mut().ok_or(ObjectError::Layout)? = name;
    *initial.get_mut(1).ok_or(ObjectError::Layout)? = pattern;
    ncl_object::with_rooted_slice(&mut ctx, &initial, |ctx, roots| {
        let attempt = |ctx: &mut ThreadContext, roots: &[Word]| -> Result {
            let name = *roots.first().ok_or(ObjectError::Layout)?;
            if compiler_macro {
                macro_function_lambda_impl(
                    ctx,
                    &runtime,
                    name,
                    *roots.get(1).ok_or(ObjectError::Layout)?,
                    &[],
                    true,
                )
            } else {
                finish_function_definition(ctx, &runtime, name, "MACRO-FUNCTION", Word::NIL)
            }
        };
        assert!(attempt(ctx, roots)?.is_cons());
        ctx.collect(true)?;
        let mut next = 2;
        let mut reserve = None;
        for size in [65_536, 4_096, 256] {
            let start = next;
            loop {
                match ncl_object::allocate(ctx, &runtime, 0x7f, size) {
                    Ok(value) => {
                        *roots.get_mut(next).ok_or(ObjectError::Layout)? = value;
                        next += 1;
                    }
                    Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
            if size == 65_536 && next > start {
                let large = next.checked_sub(1).ok_or(ObjectError::Layout)?;
                *roots.get_mut(large).ok_or(ObjectError::Layout)? = Word::NIL;
                ctx.collect(true)?;
            }
            if size == 4_096 && next > start {
                reserve = Some((start, next));
            }
        }
        let (start, end) = reserve.ok_or(ObjectError::Layout)?;
        let reserve_count = if compiler_macro { 3 } else { 1 };
        if end - start < reserve_count {
            return Err(ObjectError::Layout);
        }
        for slot in roots
            .get_mut(end - reserve_count..end)
            .ok_or(ObjectError::Layout)?
        {
            *slot = Word::NIL;
        }
        ctx.collect(true)?;
        let cells_start = next;
        loop {
            match ncl_object::allocate(ctx, &runtime, 0x7f, 0) {
                Ok(value) => {
                    *roots.get_mut(next).ok_or(ObjectError::Layout)? = value;
                    next += 1;
                }
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => break,
                Err(error) => return Err(error),
            }
        }
        let mut failures = 0;
        for released in 0..=(next - cells_start) {
            if released > 0 {
                *roots.get_mut(next - released).ok_or(ObjectError::Layout)? = Word::NIL;
                ctx.collect(true)?;
            }
            match attempt(ctx, roots) {
                Ok(value) => {
                    assert!(value.is_cons());
                    assert!(failures > 0);
                    return Ok(());
                }
                Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                    failures += 1;
                }
                Err(error) => return Err(error),
            }
        }
        Err(ObjectError::Layout)
    })
}

#[test]
fn function_definition_recovers_at_each_capacity_boundary() -> Result<()> {
    sweep_allocation_failures(false)
}

#[test]
fn compiler_macro_recovers_at_each_capacity_boundary() -> Result<()> {
    sweep_allocation_failures(true)
}
