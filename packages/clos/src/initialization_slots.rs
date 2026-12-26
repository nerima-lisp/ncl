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
/// instance of it; a user method of ALLOCATE-INSTANCE may return another one,
/// or one that has methods of its own.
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
        let initializers = [initialize, shared];
        ncl_clos::instance_memo(
            scope,
            runtime,
            kind,
            &generics,
            &initializers,
            class,
            compute,
        )?
    } else {
        compute(scope)?
    };
    let accepted_word = scope.get(accepted).as_word();
    if accepts_every_key(scope, accepted_word, initargs)? {
        return Ok(());
    }
    ncl_clos::check_initialization_arguments(scope, runtime, initargs, accepted)
}

fn check_new_instance_initargs<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
) -> Result<(), ObjectError> {
    if initargs.is_empty() {
        return Ok(());
    }
    let accepted = ncl_clos::class_memo(
        scope,
        runtime,
        "%CLOS-NEW-INSTANCE-INITARGS",
        &["ALLOCATE-INSTANCE", "INITIALIZE-INSTANCE", "SHARED-INITIALIZE"],
        class,
        |scope| {
            let declared = declared_initargs(scope, class)?;
            ncl_clos::accepted_new_instance_arguments(scope, runtime, class, declared)
        },
    )?;
    ncl_clos::check_initialization_arguments(scope, runtime, initargs, accepted)
}

/// Whether `accepted`, a list of keys or `T`, has every key of `initargs`. The
/// arguments may be valid without that: `:ALLOW-OTHER-KEYS` allows any key.
fn accepts_every_key<'scope>(
    scope: &Scope<'scope>,
    accepted: Word,
    initargs: &HandleVec<'scope, Word>,
) -> Result<bool, ObjectError> {
    if accepted == Word::TRUE {
        return Ok(true);
    }
    let accepted = slot_name_words(scope.context(), accepted)?;
    Ok(initargs
        .iter()
        .step_by(2)
        .all(|key| accepted.contains(&scope.get(*key).as_word())))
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

/// The number of fields that `slot_initializations` keeps for a slot: the two of
/// `SlotInitialization` around what `slot_initfunction` finds, or `NIL`.
const SLOT_INITIALIZATION_FIELDS: usize = 3;

/// The arguments and the place of a slot. The words are not roots.
#[derive(Clone, Copy)]
struct SlotInitialization {
    /// The only one of the `slot_keys`, or a list of them.
    keys: Word,
    /// The `shared_cell` of the slot, or `NIL`.
    cell: Word,
}

impl SlotInitialization {
    /// The value of the leftmost argument that names the slot.
    fn supplied(self, ctx: &ThreadContext, initargs: &[Word]) -> Result<Option<Word>, ObjectError> {
        let pairs = initargs.as_chunks::<2>().0;
        let value = |keys: &[Word]| {
            pairs
                .iter()
                .find(|[key, _]| keys.contains(key))
                .map(|[_, value]| *value)
        };
        Ok(if pairs.is_empty() {
            None
        } else if self.keys.is_cons() {
            value(&slot_name_words(ctx, self.keys)?)
        } else {
            value(&[self.keys])
        })
    }

    fn read(
        self,
        ctx: &ThreadContext,
        instance: Instance,
        index: usize,
    ) -> Result<Word, ObjectError> {
        if self.cell == Word::NIL {
            slot_ref(ctx, instance, index)
        } else {
            ncl_object::car(ctx, self.cell)
        }
    }

    fn write(
        self,
        ctx: &mut ThreadContext,
        instance: Instance,
        index: usize,
        value: Word,
    ) -> Result<(), ObjectError> {
        if self.cell == Word::NIL {
            slot_set(ctx, instance, index, value)
        } else {
            ncl_object::rplaca(ctx, self.cell, value).map(|_| ())
        }
    }
}

/// A simple vector with the `SLOT_INITIALIZATION_FIELDS` of each slot of `class`.
///
/// A slot descriptor is `#(name initarg initfunction)`; a shorter vector or a
/// bare symbol has neither an initarg nor an initfunction.
fn slot_initializations<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
) -> Result<Handle<'scope, Word>, ObjectError> {
    let kind = "%CLOS-SLOT-INITIALIZATIONS";
    ncl_clos::class_memo(scope, runtime, kind, &[], class, |scope| {
        let slot_count = class_slots(scope.context(), scope.get(class).as_word())?.len();
        let mut fields = scope.root_many(&[]);
        for index in 0..slot_count {
            let class_word = scope.get(class).as_word();
            let ctx = scope.context();
            let slot = class_slot(ctx, class_word, index)?;
            let has_initfunction = matches!(classify_object(ctx, slot), ObjectRef::SimpleVector(_))
                && simple_vector_length(ctx, slot)? > 2;
            let initfunction = if has_initfunction {
                slot_initfunction(ctx, class_word, slot)?
            } else {
                Word::NIL
            };
            let initfunction = if initfunction.is_unbound() {
                Word::NIL
            } else {
                initfunction
            };
            let cell = descriptor_cell(ctx, slot).unwrap_or(Word::NIL);
            let keys = slot_keys(ctx, class_word, slot)?;
            let initfunction = scope.root(Local::from_word(initfunction));
            let cell = scope.root(Local::from_word(cell));
            let keys = match keys.as_slice() {
                [only] if !only.is_cons() => scope.root(Local::from_word(*only)),
                keys => {
                    let keys = keys
                        .iter()
                        .copied()
                        .map(Local::from_word)
                        .collect::<Vec<_>>();
                    let keys = scope.root_many(&keys);
                    scope.make_list(runtime, &keys)?
                }
            };
            // check-added-lines: allow(index) Array literal, not indexing.
            for field in [keys, initfunction, cell] {
                let word = scope.get(field).as_word();
                fields.push(scope, Local::from_word(word));
            }
        }
        scope.make_simple_vector(runtime, &fields)
    })
}

fn class_slot(ctx: &ThreadContext, class: Word, index: usize) -> Result<Word, ObjectError> {
    class_slots(ctx, class)?
        .get(index)
        .copied()
        .ok_or(ObjectError::Layout)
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
    if scope.get(slot_names).as_word() == Word::NIL {
        let class_word = scope.get(class).as_word();
        let slots = class_slots(scope.context(), class_word)?;
        let initargs = scope
            .get_many(initargs)
            .into_iter()
            .map(Local::as_word)
            .collect::<Vec<_>>();
        let target = Instance::from_word(scope.get(instance).as_word());
        for (index, slot) in slots.into_iter().enumerate() {
            let keys = slot_keys(scope.context(), class_word, slot)?;
            if let Some([_, value]) = initargs
                .as_chunks::<2>()
                .0
                .iter()
                .find(|[key, _]| keys.contains(key))
            {
                write_slot(scope.context_mut(), target, index, *value)?;
            }
        }
        return Ok(());
    }
    let mut initializations = slot_initializations(scope, runtime, class)?;
    let known = scope.get(initializations).as_word();
    let slot_count = simple_vector_length(scope.context(), known)? / SLOT_INITIALIZATION_FIELDS;
    let mut slots = 0..slot_count;
    while let Some((index, initfunction)) = next_initfunction(
        scope,
        instance,
        class,
        slot_names,
        initargs,
        initializations,
        slots,
    )? {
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
        slots = index + 1..slot_count;
        if slots.is_empty() {
            break;
        }
        // CLHS 4.3.6: an initform can redefine the class, and the slots after
        // it follow the new definition.
        initializations = slot_initializations(scope, runtime, class)?;
    }
    Ok(())
}

/// Stores the supplied initialization arguments in `slots`, up to the first slot
/// that its initform must fill, and returns that slot and the function to call.
fn next_initfunction<'scope>(
    scope: &mut Scope<'scope>,
    instance: Handle<'scope, Word>,
    class: Handle<'scope, Word>,
    slot_names: Handle<'scope, Word>,
    initargs: &HandleVec<'scope, Word>,
    initializations: Handle<'scope, Word>,
    slots: core::ops::Range<usize>,
) -> Result<Option<(usize, Word)>, ObjectError> {
    let initializations = scope.get(initializations).as_word();
    let initializations = vector_words(scope.context(), initializations)?;
    let initargs = scope
        .get_many(initargs)
        .into_iter()
        .map(Local::as_word)
        .collect::<Vec<_>>();
    let [names, class] = [slot_names, class].map(|handle| scope.get(handle).as_word());
    let target = Instance::from_word(scope.get(instance).as_word());
    let ctx = scope.context_mut();
    // An initform can change the class of the instance.
    let same_class = ncl_object::instance_class(ctx, target)? == class;
    let initializations = initializations.as_chunks::<SLOT_INITIALIZATION_FIELDS>().0;
    for index in slots {
        let &[keys, initfunction, cell] = initializations.get(index).ok_or(ObjectError::Layout)?;
        let cell = if same_class {
            cell
        } else {
            shared_cell(ctx, target, index)?.unwrap_or(Word::NIL)
        };
        let slot = SlotInitialization { keys, cell };
        if let Some(value) = slot.supplied(ctx, &initargs)? {
            slot.write(ctx, target, index, value)?;
        } else if initfunction != Word::NIL
            && slot.read(ctx, target, index)?.is_unbound()
            && names_slot(ctx, names, class, index)?
        {
            return Ok(Some((index, initfunction)));
        }
    }
    Ok(None)
}
