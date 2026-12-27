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
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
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

/// How often `wanted` appears in `form`, in car or cdr position.
fn occurrences(ctx: &ThreadContext, form: Word, wanted: Word) -> Result<usize, ObjectError> {
    if form == wanted {
        return Ok(1);
    }
    if !form.is_cons() {
        return Ok(0);
    }
    Ok(occurrences(ctx, ncl_object::car(ctx, form)?, wanted)?
        + occurrences(ctx, ncl_object::cdr(ctx, form)?, wanted)?)
}

/// Expands `(operator NAME middle... (BODY-FORM))` for a young name and a young
/// last form, and counts how often the expansion refers to each of them.
///
/// Every call uses a new runtime, so the symbols that the expansion needs are
/// interned, and therefore allocated, during the expansion itself.
fn input_occurrences(
    operator: &str,
    middle: &[Word],
    stress: bool,
) -> Result<(usize, usize), ObjectError> {
    let (runtime, mut ctx) = precise_gc_fixture()?;
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in [operator, "YOUNG-DEFINITION-NAME", "BODY-FORM"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let [head, name, body_operator] = roots.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let last = list(&mut ctx, &runtime, &[body_operator.get()])?;
    let last = ncl_object::HeapRootedWord::new(&ctx, last)?;
    let mut parts = vec![head.get(), name.get()];
    parts.extend_from_slice(middle);
    parts.push(last.get());
    let form = list(&mut ctx, &runtime, &parts)?;
    let callback = crate::callback_for(operator).ok_or(ObjectError::UndefinedFunction)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(stress);

    let expansion = callback(
        &mut ctx,
        &runtime,
        &ncl_object::BuiltinArgs::new(&[form]),
        &mut ncl_object::MultipleValues::new(),
    )?;
    ctx.set_gc_stress(false);

    Ok((
        occurrences(&ctx, expansion, name.get())?,
        occurrences(&ctx, expansion, last.get())?,
    ))
}

/// Checks that collections during the expansion lose no reference to the name
/// or to the last form.
fn expansion_keeps_its_inputs(operator: &str, middle: &[Word]) -> Result<(), ObjectError> {
    let expected = input_occurrences(operator, middle, false)?;
    assert!(expected.0 > 0 && expected.1 > 0, "{operator}: {expected:?}");
    assert_eq!(
        input_occurrences(operator, middle, true)?,
        expected,
        "{operator}: references to the name and to the last form"
    );
    Ok(())
}

#[test]
fn defvar_keeps_its_name_and_value_across_allocations() -> Result<(), ObjectError> {
    expansion_keeps_its_inputs("DEFVAR", &[])
}

#[test]
fn defparameter_keeps_its_name_and_value_across_allocations() -> Result<(), ObjectError> {
    expansion_keeps_its_inputs("DEFPARAMETER", &[])
}

#[test]
fn defmacro_keeps_its_name_and_body_across_allocations() -> Result<(), ObjectError> {
    expansion_keeps_its_inputs("DEFMACRO", &[Word::NIL])
}

#[test]
fn deftype_keeps_its_name_and_body_across_allocations() -> Result<(), ObjectError> {
    expansion_keeps_its_inputs("DEFTYPE", &[Word::NIL])
}

#[test]
fn etypecase_keeps_its_types_across_allocations() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = precise_gc_fixture()?;
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in [
        "ETYPECASE",
        "YOUNG-TYPE-NAME",
        "FIRST-FORM",
        "SECOND-FORM",
        "SUBJECT",
    ] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let [head, type_name, first, second, subject] = roots.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let clause = list(
        &mut ctx,
        &runtime,
        &[type_name.get(), first.get(), second.get()],
    )?;
    let form = list(&mut ctx, &runtime, &[head.get(), subject.get(), clause])?;
    let form = ncl_object::HeapRootedWord::new(&ctx, form)?;
    let callback = crate::callback_for("ETYPECASE").ok_or(ObjectError::UndefinedFunction)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let expansion = callback(
        &mut ctx,
        &runtime,
        &ncl_object::BuiltinArgs::new(&[form.get()]),
        &mut ncl_object::MultipleValues::new(),
    )?;
    ctx.set_gc_stress(false);

    // (let (binding) (if (typep tmp 'type) body (error ... :expected-type '(or type))))
    let expansion = elements(&mut ctx, expansion)?;
    let branch = elements(&mut ctx, expansion[2])?;
    let test = elements(&mut ctx, branch[1])?;
    assert_eq!(elements(&mut ctx, test[2])?[1], type_name.get());
    let fallback = elements(&mut ctx, branch[3])?;
    let expected = elements(&mut ctx, fallback[5])?;
    assert_eq!(elements(&mut ctx, expected[1])?[1], type_name.get());
    Ok(())
}
