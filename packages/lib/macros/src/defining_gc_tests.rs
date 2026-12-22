use super::*;

/// Whether `form` is, or contains in car or cdr position, `wanted`.
fn mentions(ctx: &ThreadContext, form: Word, wanted: Word) -> Result<bool, ObjectError> {
    Ok(form == wanted
        || (form.is_cons()
            && (mentions(ctx, ncl_object::car(ctx, form)?, wanted)?
                || mentions(ctx, ncl_object::cdr(ctx, form)?, wanted)?)))
}

fn precise_gc_fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    crate::register(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    Ok((runtime, ctx))
}

#[test]
fn deftype_lambda_list_keeps_earlier_parameters_while_building_later_ones()
-> Result<(), ObjectError> {
    let (runtime, mut ctx) = precise_gc_fixture()?;
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in ["&OPTIONAL", "FIRST-PARAMETER", "SECOND-PARAMETER"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let words = roots
        .iter()
        .map(ncl_object::HeapRootedWord::get)
        .collect::<Vec<_>>();
    let lambda_list = list(&mut ctx, &runtime, &words)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let result = super::deftype_lambda_list::deftype_lambda_list(&mut ctx, &runtime, lambda_list)?;
    ctx.set_gc_stress(false);

    let result = elements(&mut ctx, result)?;
    assert_eq!(result.len(), 3);
    for (parameter, name) in result.iter().skip(1).zip(roots.iter().skip(1)) {
        assert_eq!(ncl_object::car(&ctx, *parameter)?, name.get());
    }
    Ok(())
}

#[test]
fn macro_lambda_keeps_its_whole_form_variable_across_destructuring() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = precise_gc_fixture()?;
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in ["MACRO-NAME", "MACRO-ARGUMENT"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let [name, argument] = roots.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let lambda_list = list(&mut ctx, &runtime, &[argument.get()])?;
    let mut lambda_list_root = ncl_object::HeapRootedWords::default();
    lambda_list_root.push(&ctx, lambda_list)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let lambda = super::macro_definition::macro_function_lambda(
        &mut ctx,
        &runtime,
        name.get(),
        lambda_list,
        &[argument.get()],
        super::macro_definition::MacroParameters::FormAndEnvironment,
    )?;
    ctx.set_gc_stress(false);

    let lambda = elements(&mut ctx, lambda)?;
    let parameters = elements(&mut ctx, lambda[1])?;
    assert_eq!(parameters.len(), 2);
    ncl_object::symbol_name(&ctx, parameters[0])?;
    assert!(mentions(&ctx, lambda[2], parameters[0])?);
    Ok(())
}
