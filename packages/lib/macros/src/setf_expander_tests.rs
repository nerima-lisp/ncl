use super::*;
use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, LambdaList, MultipleValues, Runtime, ThreadContext, Word,
};

const PLACE_PARAMETER: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("PLACE"),
    ty: ncl_object::ParameterType::Any,
};

const ENVIRONMENT_PARAMETER: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ENVIRONMENT"),
    ty: ncl_object::ParameterType::Any,
};

fn five_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let place = args.required(0)?;
    let parts = elements(ctx, place)?;
    let target = *parts.get(1).ok_or(ObjectError::TypeError)?;
    let temporary = symbol(ctx, runtime, "TEMPORARY")?;
    let store = symbol(ctx, runtime, "STORE")?;
    let temporaries = list(ctx, runtime, &[temporary])?;
    let forms = list(ctx, runtime, &[target])?;
    let stores = list(ctx, runtime, &[store])?;
    values.set(&[temporaries, forms, stores, store, temporary]);
    Ok(temporaries)
}

fn four_values(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let primary = five_values(ctx, runtime, args, values)?;
    let first_four = values
        .as_slice()
        .iter()
        .take(4)
        .copied()
        .collect::<Vec<_>>();
    values.set(&first_four);
    Ok(primary)
}

fn invalid_list_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let primary = five_values(ctx, runtime, args, values)?;
    let place = args.required(0)?;
    let parts = elements(ctx, place)?;
    let index = parts
        .get(1)
        .and_then(|word| word.as_fixnum())
        .ok_or(ObjectError::TypeError)?;
    let mut returned = values.as_slice().to_vec();
    let slot = returned
        .get_mut(usize::try_from(index).map_err(|_| ObjectError::TypeError)?)
        .ok_or(ObjectError::TypeError)?;
    *slot = Word::fixnum(42);
    values.set(&returned);
    Ok(primary)
}

fn failing_expander(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    _args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::TypeError)
}

fn install(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operator: Word,
    callback: ncl_object::RustBuiltin,
) -> Result<(), ObjectError> {
    let function = runtime.register_builtin(
        ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("PLACE-EXPANDER")),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: LambdaList::fixed(&[PLACE_PARAMETER, ENVIRONMENT_PARAMETER]),
                convention: BuiltinConvention::Direct(Arity::exact(2)),
            },
            callback,
        ),
    )?;
    set_definition(ctx, runtime, operator, function.as_word())
}

fn set_definition(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operator: Word,
    value: Word,
) -> Result<(), ObjectError> {
    let property = {
        let mut scope = ncl_object::Scope::new(ctx);
        let property = scope.intern(runtime, "NCL", "DEFINITION")?;
        scope.get(property).as_word()
    };
    let setter = runtime
        .function(ctx, "NCL-EXT", "GET-SET")
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(
        ctx,
        ncl_object::FunctionObject::try_from(setter)?,
        &[operator, property, value],
    )?;
    Ok(())
}

#[test]
fn defined_expander_passes_all_five_values_through_place() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "CUSTOM-PLACE")?;
    let target = symbol(&mut ctx, &runtime, "TARGET")?;
    let temporary = symbol(&mut ctx, &runtime, "TEMPORARY")?;
    let store = symbol(&mut ctx, &runtime, "STORE")?;
    install(&mut ctx, &runtime, operator, five_values)?;
    let input = list(&mut ctx, &runtime, &[operator, target])?;
    let expansion = place(&mut ctx, &runtime, PlaceRegistry::new(&runtime), input)?;
    assert_eq!(expansion.temporary_variables, vec![temporary]);
    assert_eq!(expansion.value_forms, vec![target]);
    assert_eq!(expansion.store_variables, vec![store]);
    assert_eq!(expansion.store_form, store);
    assert_eq!(expansion.access_form, temporary);
    Ok(())
}

#[test]
fn defsetf_cons_property_is_not_a_function_expander() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "DEFSETF-PLACE")?;
    let property = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    set_definition(&mut ctx, &runtime, operator, property)?;
    let input = list(&mut ctx, &runtime, &[operator])?;
    assert!(
        defsetf::defined_expander_place(&mut ctx, &runtime, input, operator, Word::NIL)?.is_none()
    );
    Ok(())
}

#[test]
fn property_lookup_errors_propagate_from_both_place_paths() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let invalid_operator = Word::fixnum(7);
    assert!(matches!(
        defsetf::defined_expander_place(&mut ctx, &runtime, Word::NIL, invalid_operator, Word::NIL),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        defsetf::defsetf_place(&mut ctx, &runtime, invalid_operator, &[]),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn defined_expander_rejects_non_list_components() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "INVALID-PLACE")?;
    install(&mut ctx, &runtime, operator, invalid_list_value)?;
    for index in 0..3 {
        let input = list(&mut ctx, &runtime, &[operator, Word::fixnum(index)])?;
        assert!(matches!(
            place(&mut ctx, &runtime, PlaceRegistry::new(&runtime), input),
            Err(ObjectError::TypeError)
        ));
    }
    Ok(())
}

#[test]
fn defined_expander_propagates_callback_failure() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "FAILING-PLACE")?;
    install(&mut ctx, &runtime, operator, failing_expander)?;
    let input = list(&mut ctx, &runtime, &[operator])?;
    assert!(matches!(
        place(&mut ctx, &runtime, PlaceRegistry::new(&runtime), input),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn malformed_defsetf_definitions_are_rejected() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "BAD-DEFSETF")?;
    let updater = symbol(&mut ctx, &runtime, "UPDATER")?;
    let place_parameter = symbol(&mut ctx, &runtime, "PLACE-PARAMETER")?;
    let places = list(&mut ctx, &runtime, &[place_parameter])?;
    let bad_stores = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
    let function = runtime
        .function(&mut ctx, "NCL-EXT", "GET-SET")
        .ok_or(ObjectError::UndefinedFunction)?;
    for definition in [
        vec![updater, Word::fixnum(1)],
        vec![updater, updater, updater],
        vec![places, Word::NIL, Word::NIL],
        vec![places, bad_stores, Word::NIL],
        vec![function],
        vec![function, Word::NIL],
        vec![function, Word::NIL, Word::NIL],
        vec![function, Word::NIL, Word::fixnum(-1)],
        vec![function, Word::NIL, Word::fixnum(1), Word::NIL],
        vec![Word::fixnum(3), Word::NIL, Word::fixnum(1)],
    ] {
        let property = list(&mut ctx, &runtime, &definition)?;
        set_definition(&mut ctx, &runtime, operator, property)?;
        assert!(matches!(
            defsetf::defsetf_place(&mut ctx, &runtime, operator, &[Word::fixnum(1)]),
            Err(ObjectError::TypeError)
        ));
    }
    Ok(())
}

fn variable_list(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(0)
}

#[test]
fn long_defsetf_passes_the_stores_before_the_temporaries() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    ctx.set_strict_forwarding(true);
    let operator = symbol(&mut ctx, &runtime, "LONG-PLACE")?;
    let operator = HeapRootedWord::new(&ctx, operator)?;
    let function = runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("STORE-FORM")),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: LambdaList::fixed(&[PLACE_PARAMETER]),
                convention: BuiltinConvention::Direct(Arity::exact(1)),
            },
            variable_list,
        ),
    )?;
    let property = list(
        &mut ctx,
        &runtime,
        &[function.as_word(), Word::NIL, Word::fixnum(2)],
    )?;
    set_definition(&mut ctx, &runtime, operator.get(), property)?;
    ctx.set_gc_stress(true);
    let expansion = defsetf::defsetf_place(&mut ctx, &runtime, operator.get(), &[Word::fixnum(7)])?;
    ctx.set_gc_stress(false);
    let expansion = expansion.ok_or(ObjectError::TypeError)?;
    let [first, second] = expansion.store_variables.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let [temporary] = expansion.temporary_variables.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    assert_eq!(expansion.value_forms, vec![Word::fixnum(7)]);
    assert_eq!(
        elements(&mut ctx, expansion.store_form)?,
        vec![*first, *second, *temporary]
    );
    assert_eq!(
        elements(&mut ctx, expansion.access_form)?,
        vec![operator.get(), *temporary]
    );
    Ok(())
}

#[test]
fn defined_expander_rejects_four_values() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "SHORT-PLACE")?;
    let target = symbol(&mut ctx, &runtime, "TARGET")?;
    install(&mut ctx, &runtime, operator, four_values)?;
    let input = list(&mut ctx, &runtime, &[operator, target])?;
    assert!(matches!(
        place(&mut ctx, &runtime, PlaceRegistry::new(&runtime), input),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}
