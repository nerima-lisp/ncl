/// Refuses an initialization argument that neither a slot of `class` nor a
/// method applicable to one of the `calls` declares.
fn check_initargs<'scope, const N: usize>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
    calls: [(&str, Vec<Word>); N],
) -> Result<(), ObjectError> {
    let calls = calls.map(|(name, arguments)| {
        let arguments = arguments.into_iter().map(Local::from_word).collect::<Vec<_>>();
        (name, scope.root_many(&arguments))
    });
    let declared = declared_initargs(scope, class)?;
    ncl_clos::check_initialization_arguments(scope, runtime, initargs, declared, &calls)
}

/// The keys that initialize the slots of `class`.
fn declared_initargs<'scope>(
    scope: &mut Scope<'scope>,
    class: Handle<'scope, Word>,
) -> Result<Vec<Handle<'scope, Word>>, ObjectError> {
    let class_word = scope.get(class).as_word();
    let mut keys = Vec::new();
    for slot in class_slots(scope.context(), class_word)? {
        keys.extend(slot_keys(scope.context(), class_word, slot)?);
    }
    Ok(keys
        .into_iter()
        .map(|key| scope.root(Local::from_word(key)))
        .collect())
}

/// Every `:INITARG` that a class of the precedence list declares for `slot`; a
/// slot without one is keyed by its name.
fn slot_keys(ctx: &ThreadContext, class: Word, slot: Word) -> Result<Vec<Word>, ObjectError> {
    if !matches!(classify_object(ctx, slot), ObjectRef::SimpleVector(_))
        || simple_vector_length(ctx, slot)? == 0
    {
        return Ok(vec![slot]);
    }
    let name = simple_vector_ref(ctx, slot, 0)?;
    let mut keys = Vec::new();
    if is_standard_class(ctx, class)? {
        for ancestor in ncl_clos::mop::class_precedence_order(ctx, class)? {
            if let Some(direct) = direct_slot(ctx, ancestor, name)? {
                keys.extend(listed_initargs(ctx, direct)?);
            }
        }
    } else {
        keys.extend(listed_initargs(ctx, slot)?);
    }
    if keys.is_empty() {
        keys.push(name);
    }
    Ok(keys)
}

/// The `:INITARG`s of a slot descriptor: none, one symbol, or a list.
fn listed_initargs(ctx: &ThreadContext, slot: Word) -> Result<Vec<Word>, ObjectError> {
    if simple_vector_length(ctx, slot)? <= 1 {
        return Ok(Vec::new());
    }
    let initarg = simple_vector_ref(ctx, slot, 1)?;
    if initarg.is_cons() {
        slot_name_words(ctx, initarg)
    } else {
        Ok((initarg != Word::NIL).then_some(initarg).into_iter().collect())
    }
}

/// The descriptor of the slot `name` that `class` itself defines.
fn direct_slot(ctx: &ThreadContext, class: Word, name: Word) -> Result<Option<Word>, ObjectError> {
    if !matches!(classify_object(ctx, class), ObjectRef::SimpleVector(_))
        || simple_vector_length(ctx, class)? <= CLASS_SLOTS
    {
        return Ok(None);
    }
    let slots = simple_vector_ref(ctx, class, CLASS_SLOTS)?;
    if slots == Word::NIL {
        return Ok(None);
    }
    for index in 0..simple_vector_length(ctx, slots)? {
        let slot = simple_vector_ref(ctx, slots, index)?;
        if matches!(classify_object(ctx, slot), ObjectRef::SimpleVector(_))
            && simple_vector_length(ctx, slot)? > 0
            && simple_vector_ref(ctx, slot, 0)? == name
        {
            return Ok(Some(slot));
        }
    }
    Ok(None)
}

/// CLHS 7.5.3: the `:INITFORM` function of the most specific class that
/// supplies one for `slot`, or the unbound marker.
fn slot_initfunction(ctx: &ThreadContext, class: Word, slot: Word) -> Result<Word, ObjectError> {
    if is_standard_class(ctx, class)? {
        let name = simple_vector_ref(ctx, slot, 0)?;
        for ancestor in ncl_clos::mop::class_precedence_order(ctx, class)? {
            if let Some(direct) = direct_slot(ctx, ancestor, name)?
                && simple_vector_length(ctx, direct)? > 2
            {
                let initfunction = simple_vector_ref(ctx, direct, 2)?;
                if !initfunction.is_unbound() {
                    return Ok(initfunction);
                }
            }
        }
    }
    simple_vector_ref(ctx, slot, 2)
}

/// A slot descriptor is `#(name initarg initfunction)`; a shorter vector or a
/// bare symbol has neither an initarg nor an initfunction.
fn initialize_slots<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    instance: Handle<'scope, Word>,
    class: Handle<'scope, Word>,
    slot_names: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
    values: &mut MultipleValues,
) -> Result<(), ObjectError> {
    let slot_count = class_slots(scope.context(), scope.get(class).as_word())?.len();
    for index in 0..slot_count {
        let slot = *class_slots(scope.context(), scope.get(class).as_word())?
            .get(index)
            .ok_or(ObjectError::Layout)?;
        let length = if matches!(
            classify_object(scope.context(), slot),
            ObjectRef::SimpleVector(_)
        ) {
            simple_vector_length(scope.context(), slot)?
        } else {
            0
        };
        let slot_name = if length > 0 {
            simple_vector_ref(scope.context(), slot, 0)?
        } else {
            slot
        };
        let class_word = scope.get(class).as_word();
        let keys = slot_keys(scope.context(), class_word, slot)?;
        let initarg_words = scope
            .get_many(initargs)
            .into_iter()
            .map(Local::as_word)
            .collect::<Vec<_>>();
        let target = Instance::from_word(scope.get(instance).as_word());
        if let Some(value) = InitArgList::new(&initarg_words).value_for_any(&keys) {
            write_slot(scope.context_mut(), target, index, value.0)?;
            continue;
        }
        if length <= 2 || !read_slot(scope.context(), target, index)?.is_unbound() {
            continue;
        }
        let initfunction = slot_initfunction(scope.context(), class_word, slot)?;
        let names = scope.get(slot_names).as_word();
        // check-added-lines: allow(unbound) a slot without :INITFORM stays unbound
        if initfunction.is_unbound()
            || (names != Word::TRUE
                && !slot_name_words(scope.context(), names)?.contains(&slot_name))
        {
            continue;
        }
        let function = scope.root(Local::from_word(initfunction));
        let no_arguments = scope.root_many(&[]);
        let value = scope.call_function(
            runtime,
            function,
            &no_arguments,
            &mut BuiltinFunctionCaller,
            values,
        )?;
        let value = scope.get(value).as_word();
        let target = Instance::from_word(scope.get(instance).as_word());
        write_slot(scope.context_mut(), target, index, value)?;
    }
    Ok(())
}
