fn slot_index(
    ctx: &ThreadContext,
    instance: Instance,
    designator: Word,
) -> Result<usize, ObjectError> {
    if let Ok(index) = Fixnum::try_from_word(designator) {
        return usize::try_from(index.value()).map_err(|_| ObjectError::TypeError);
    }
    let class = instance_class(ctx, instance)?;
    let slots = simple_vector_ref(ctx, class, CLASS_EFFECTIVE_SLOTS)?;
    for index in 0..simple_vector_length(ctx, slots)? {
        let descriptor = simple_vector_ref(ctx, slots, index)?;
        if slot_key(ctx, descriptor)? == designator {
            return Ok(index);
        }
    }
    Err(ObjectError::TypeError)
}

/// The stored word of a slot, which is the unbound marker for an unbound slot.
/// The marker must not reach Lisp code.
fn stored_slot(ctx: &mut ThreadContext, args: &BuiltinArgs<'_>) -> Result<Word, ObjectError> {
    let instance = instance_arg(ctx, args.required(0)?)?;
    let index = slot_index(ctx, instance, args.required(1)?)?;
    initialization::read_slot(ctx, instance, index)
}

fn slot_value_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let value = stored_slot(ctx, args)?;
    if !value.is_unbound() {
        return Ok(value);
    }
    let mut scope = Scope::new(ctx);
    let instance = scope.root(Local::from_word(args.required(0)?));
    let slot_name = scope.root(Local::from_word(args.required(1)?));
    let class = instance_class(
        scope.context(),
        Instance::from_word(scope.get(instance).as_word()),
    )?;
    let class = scope.root(Local::from_word(class));
    let slot_unbound = scope.intern(runtime, COMMON_LISP, "SLOT-UNBOUND")?;
    let mut arguments = scope.root_many(&[]);
    // check-added-lines: allow(index) Array literal, not indexing.
    for argument in [class, instance, slot_name] {
        push_helper_handle(&mut scope, &mut arguments, argument);
    }
    let result = scope.call_function(
        runtime,
        slot_unbound,
        &arguments,
        &mut BuiltinFunctionCaller,
        values,
    )?;
    values.clear();
    Ok(scope.get(result).as_word())
}

fn slot_set_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let instance = instance_arg(ctx, args.required(0)?)?;
    let index = slot_index(ctx, instance, args.required(1)?)?;
    let value = args.required(2)?;
    initialization::write_slot(ctx, instance, index, value)?;
    Ok(value)
}

fn slot_boundp_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(if stored_slot(ctx, args)?.is_unbound() {
        Word::NIL
    } else {
        Word::TRUE
    })
}

fn slot_makunbound_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let instance = instance_arg(ctx, args.required(0)?)?;
    let index = slot_index(ctx, instance, args.required(1)?)?;
    initialization::write_slot(ctx, instance, index, Word::UNBOUND)?; // check-added-lines: allow(unbound) SLOT-MAKUNBOUND stores the marker
    Ok(instance.as_word())
}

/// Install the initfunction of a direct slot. Subclasses share the descriptor
/// vector, so they see the function too.
fn set_initfunction_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = class_designator(ctx, runtime, args.required(0)?)?;
    let slot_name = args.required(1)?;
    let slots = simple_vector_ref(ctx, class, CLASS_SLOTS)?;
    for index in 0..simple_vector_length(ctx, slots)? {
        let descriptor = simple_vector_ref(ctx, slots, index)?;
        if slot_key(ctx, descriptor)? == slot_name {
            ncl_object::simple_vector_set(ctx, descriptor, 2, args.required(2)?)?;
            return Ok(Word::NIL);
        }
    }
    Err(ObjectError::TypeError)
}
