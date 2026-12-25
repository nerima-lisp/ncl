/// Refuses an initialization argument that neither a slot of `class` nor a
/// method applicable to one of the `calls` declares.
fn check_initargs<'scope, const N: usize>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
    calls: [(&str, Vec<Word>); N],
) -> Result<(), ObjectError> {
    if initargs.is_empty() {
        return Ok(());
    }
    let accepted = accepted_initargs(scope, runtime, class, calls)?;
    ncl_clos::check_initialization_arguments(scope, runtime, initargs, accepted)
}

fn accepted_initargs<'scope, const N: usize>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
    calls: [(&str, Vec<Word>); N],
) -> Result<Handle<'scope, Word>, ObjectError> {
    let calls = calls.map(|(name, arguments)| {
        let arguments = arguments
            .into_iter()
            .map(Local::from_word)
            .collect::<Vec<_>>();
        (name, scope.root_many(&arguments))
    });
    let declared = declared_initargs(scope, class)?;
    ncl_clos::accepted_initialization_arguments(scope, runtime, declared, &calls)
}

/// `check_initargs` for the generic functions that MAKE-INSTANCE calls. The
/// accepted arguments are remembered for `class` when `instance` is a direct
/// instance of it; a user method of ALLOCATE-INSTANCE may return another one.
fn check_make_instance_initargs<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
    instance: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
) -> Result<(), ObjectError> {
    if initargs.is_empty() {
        return Ok(());
    }
    let generics = [
        "ALLOCATE-INSTANCE",
        "INITIALIZE-INSTANCE",
        "SHARED-INITIALIZE",
    ];
    let [allocate, initialize, shared] = generics;
    let compute = |scope: &mut Scope<'scope>| {
        let [class_word, instance_word] =
            [class, instance].map(|handle| scope.get(handle).as_word());
        let calls = [
            (allocate, vec![class_word]),
            (initialize, vec![instance_word]),
            (shared, vec![instance_word, Word::TRUE]),
        ];
        accepted_initargs(scope, runtime, class, calls)
    };
    let [class_word, instance_word] = [class, instance].map(|handle| scope.get(handle).as_word());
    let instance_class =
        ncl_object::instance_class(scope.context(), Instance::from_word(instance_word))?;
    let accepted = if instance_class == class_word {
        let kind = "%CLOS-MAKE-INSTANCE-INITARGS";
        ncl_clos::class_memo(scope, runtime, kind, &generics, class, compute)?
    } else {
        compute(scope)?
    };
    ncl_clos::check_initialization_arguments(scope, runtime, initargs, accepted)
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
        Ok((initarg != Word::NIL)
            .then_some(initarg)
            .into_iter()
            .collect())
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

/// For each slot of `class`, a cons of its `slot_keys` and of the function that
/// `slot_initfunction` finds, or `NIL` instead of that function.
///
/// A slot descriptor is `#(name initarg initfunction)`; a shorter vector or a
/// bare symbol has neither an initarg nor an initfunction.
fn slot_initializations<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
) -> Result<Handle<'scope, Word>, ObjectError> {
    ncl_clos::class_memo(
        scope,
        runtime,
        "%CLOS-SLOT-INITIALIZATIONS",
        &[],
        class,
        |scope| {
            let slot_count = class_slots(scope.context(), scope.get(class).as_word())?.len();
            let mut entries = scope.root_many(&[]);
            for index in 0..slot_count {
                let class_word = scope.get(class).as_word();
                let slot = class_slot(scope.context(), class_word, index)?;
                let has_initfunction = matches!(
                    classify_object(scope.context(), slot),
                    ObjectRef::SimpleVector(_)
                ) && simple_vector_length(scope.context(), slot)? > 2;
                let initfunction = if has_initfunction {
                    slot_initfunction(scope.context(), class_word, slot)?
                } else {
                    Word::NIL
                };
                let initfunction = if initfunction.is_unbound() {
                    Word::NIL
                } else {
                    initfunction
                };
                let keys = slot_keys(scope.context(), class_word, slot)?
                    .into_iter()
                    .map(Local::from_word)
                    .collect::<Vec<_>>();
                let keys = scope.root_many(&keys);
                let initfunction = scope.root(Local::from_word(initfunction));
                let keys = scope.make_list(runtime, &keys)?;
                let entry = scope.make_cons(runtime, keys, initfunction)?;
                let entry = scope.get(entry).as_word();
                entries.push(scope, Local::from_word(entry));
            }
            scope.make_simple_vector(runtime, &entries)
        },
    )
}

fn class_slot(ctx: &ThreadContext, class: Word, index: usize) -> Result<Word, ObjectError> {
    class_slots(ctx, class)?
        .get(index)
        .copied()
        .ok_or(ObjectError::Layout)
}

/// The entry of slot `index` in what `slot_initializations` returned, or an
/// error when the class has no such slot any more.
fn slot_initialization(
    ctx: &ThreadContext,
    initializations: Word,
    index: usize,
) -> Result<Word, ObjectError> {
    if index >= simple_vector_length(ctx, initializations)? {
        return Err(ObjectError::Layout);
    }
    simple_vector_ref(ctx, initializations, index)
}

/// Whether the `slot_names` of SHARED-INITIALIZE, a list or `T`, name slot
/// `index` of `class`.
fn names_slot(
    ctx: &ThreadContext,
    slot_names: Word,
    class: Word,
    index: usize,
) -> Result<bool, ObjectError> {
    if slot_names == Word::TRUE {
        return Ok(true);
    }
    let name = simple_vector_ref(ctx, class_slot(ctx, class, index)?, 0)?;
    Ok(slot_name_words(ctx, slot_names)?.contains(&name))
}

fn initialize_slots<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    instance: Handle<'scope, Word>,
    class: Handle<'scope, Word>,
    slot_names: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
    values: &mut MultipleValues,
) -> Result<(), ObjectError> {
    let mut initializations = slot_initializations(scope, runtime, class)?;
    let slot_count = simple_vector_length(scope.context(), scope.get(initializations).as_word())?;
    let mut initform_ran = false;
    for index in 0..slot_count {
        // CLHS 4.3.6: an initform can redefine the class, and the slots after
        // it follow the new definition.
        if initform_ran {
            initializations = slot_initializations(scope, runtime, class)?;
            initform_ran = false;
        }
        let known = scope.get(initializations).as_word();
        let entry = slot_initialization(scope.context(), known, index)?;
        let keys = slot_name_words(scope.context(), ncl_object::car(scope.context(), entry)?)?;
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
        let initfunction = ncl_object::cdr(scope.context(), entry)?;
        if initfunction == Word::NIL || !read_slot(scope.context(), target, index)?.is_unbound() {
            continue;
        }
        let [names, class_word] = [slot_names, class].map(|handle| scope.get(handle).as_word());
        if !names_slot(scope.context(), names, class_word, index)? {
            continue;
        }
        initform_ran = true;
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
