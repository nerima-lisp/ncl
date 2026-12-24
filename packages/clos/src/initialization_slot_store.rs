/// The cell holding a class-allocated slot: the fourth field of its descriptor.
fn shared_cell(
    ctx: &ThreadContext,
    instance: Instance,
    index: usize,
) -> Result<Option<Word>, ObjectError> {
    let class = ncl_object::instance_class(ctx, instance)?;
    let Some(slot) = class_slots(ctx, class)?.get(index).copied() else {
        return Ok(None);
    };
    if matches!(classify_object(ctx, slot), ObjectRef::SimpleVector(_))
        && simple_vector_length(ctx, slot)? > 3
    {
        return simple_vector_ref(ctx, slot, 3).map(Some);
    }
    Ok(None)
}

/// The stored word of slot `index`, wherever the slot is allocated.
///
/// # Errors
/// Returns an object error when the instance or its class cannot be read.
pub fn read_slot(
    ctx: &ThreadContext,
    instance: Instance,
    index: usize,
) -> Result<Word, ObjectError> {
    shared_cell(ctx, instance, index)?.map_or_else(
        || slot_ref(ctx, instance, index),
        |cell| ncl_object::car(ctx, cell),
    )
}

/// Store a word in slot `index`, wherever the slot is allocated.
///
/// # Errors
/// Returns an object error when the instance or its class cannot be read.
pub fn write_slot(
    ctx: &mut ThreadContext,
    instance: Instance,
    index: usize,
    value: Word,
) -> Result<(), ObjectError> {
    match shared_cell(ctx, instance, index)? {
        Some(cell) => ncl_object::rplaca(ctx, cell, value).map(|_| ()),
        None => slot_set(ctx, instance, index, value),
    }
}

/// The supplied initialization arguments followed by the default initargs of
/// the class precedence list that they do not supply.
fn defaulted_initargs<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
    supplied: &[Word],
    values: &mut MultipleValues,
) -> Result<Vec<Word>, ObjectError> {
    let supplied = supplied
        .iter()
        .map(|word| scope.root(Local::from_word(*word)))
        .collect::<Vec<Handle<'scope, Word>>>();
    let mut result = supplied;
    let precedence =
        ncl_clos::mop::class_precedence_order(scope.context(), scope.get(class).as_word())?
            .into_iter()
            .map(|word| scope.root(Local::from_word(word)))
            .collect::<Vec<Handle<'scope, Word>>>();
    for ancestor in precedence {
        let ancestor = scope.get(ancestor).as_word();
        if !matches!(
            classify_object(scope.context(), ancestor),
            ObjectRef::SimpleVector(_)
        ) || simple_vector_length(scope.context(), ancestor)? <= CLASS_DEFAULT_INITARGS
        {
            continue;
        }
        let mut defaults = simple_vector_ref(scope.context(), ancestor, CLASS_DEFAULT_INITARGS)?;
        let mut entries: Vec<Handle<'scope, Word>> = Vec::new();
        while defaults != Word::NIL {
            let entry = ncl_object::car(scope.context(), defaults)?;
            entries.push(scope.root(Local::from_word(entry)));
            defaults = ncl_object::cdr(scope.context(), defaults)?;
        }
        for entry in entries {
            let entry = scope.get(entry).as_word();
            let key = ncl_object::car(scope.context(), entry)?;
            if result
                .iter()
                .step_by(2)
                .any(|present| scope.get(*present).as_word() == key)
            {
                continue;
            }
            let thunk = ncl_object::cdr(scope.context(), entry)?;
            let key = scope.root(Local::from_word(key));
            let thunk = scope.root(Local::from_word(thunk));
            let no_arguments = scope.root_many(&[]);
            let value = scope.call_function(
                runtime,
                thunk,
                &no_arguments,
                &mut BuiltinFunctionCaller,
                values,
            )?;
            result.push(key);
            result.push(value);
        }
    }
    Ok(result
        .into_iter()
        .map(|handle| scope.get(handle).as_word())
        .collect())
}
