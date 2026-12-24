const CHANGE_CLASS_BUILTIN: Builtin = Builtin {
    lambda_list: LambdaList::with_rest(
        &[INSTANCE_ARGUMENT, CLASS_ARGUMENT],
        INITARGS_ARGUMENT,
    ),
    convention: ncl_object::BuiltinConvention::Adapted,
};

fn slot_names_of(ctx: &ThreadContext, slots: &[Word]) -> Result<Vec<Word>, ObjectError> {
    slots
        .iter()
        .map(|slot| {
            if matches!(classify_object(ctx, *slot), ObjectRef::SimpleVector(_))
                && simple_vector_length(ctx, *slot)? > 0
            {
                simple_vector_ref(ctx, *slot, 0)
            } else {
                Ok(*slot)
            }
        })
        .collect()
}

/// Call the function named `name` in COMMON-LISP, so user methods take part.
fn call_common_lisp<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    name: &str,
    arguments: &HandleVec<'scope, Word>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let symbol = scope.intern(runtime, "COMMON-LISP", name)?;
    let function = ncl_object::symbol_function(scope.context(), scope.get(symbol).as_word())?;
    if function.is_unbound() {
        return Err(ObjectError::UndefinedFunction);
    }
    let function = scope.root(Local::from_word(function));
    let result = scope.call_function(
        runtime,
        function,
        arguments,
        &mut BuiltinFunctionCaller,
        values,
    )?;
    Ok(scope.get(result).as_word())
}

/// Whether instances of `class` are standard objects.
fn is_standard_class(ctx: &ThreadContext, class: Word) -> Result<bool, ObjectError> {
    Ok(matches!(classify_object(ctx, class), ObjectRef::SimpleVector(_))
        && simple_vector_length(ctx, class)? > CLASS_EFFECTIVE_SLOTS
        && simple_vector_ref(ctx, class, CLASS_KIND)? == Word::NIL)
}

/// Calls CHANGE-CLASS again with the class object, and returns the instance.
fn change_class_to<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    instance: Handle<'scope, Word>,
    class: Word,
    initargs: &HandleVec<'scope, Word>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let target = scope.get(instance).as_word();
    let mut arguments = scope.root_many(&[Local::from_word(target)]);
    arguments.push(scope, Local::from_word(class));
    for handle in initargs.iter().copied() {
        let word = scope.get(handle).as_word();
        arguments.push(scope, Local::from_word(word));
    }
    call_common_lisp(scope, runtime, "CHANGE-CLASS", &arguments, values)?;
    values.clear();
    Ok(scope.get(instance).as_word())
}

/// Gives the instance its new class, and returns a copy in the previous state.
fn replace_class<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    instance_handle: Handle<'scope, Word>,
    old_class: Handle<'scope, Word>,
    new_class: Handle<'scope, Word>,
) -> Result<Handle<'scope, Word>, ObjectError> {
    let instance = Instance::from_word(scope.get(instance_handle).as_word());
    let old_slots = class_slots(scope.context(), scope.get(old_class).as_word())?;
    let old_names = slot_names_of(scope.context(), &old_slots)?;
    let old_values = (0..old_slots.len())
        .map(|index| read_slot(scope.context(), instance, index))
        .collect::<Result<Vec<_>, _>>()?;
    let new_slots = class_slots(scope.context(), scope.get(new_class).as_word())?;
    let new_names = slot_names_of(scope.context(), &new_slots)?;
    let carried = new_names
        .iter()
        .map(|name| {
            old_names
                .iter()
                .position(|old| old == name)
                .and_then(|index| old_values.get(index).copied())
                // check-added-lines: allow(unbound) added slots start unbound
                .unwrap_or(Word::UNBOUND)
        })
        .collect::<Vec<_>>();

    let previous_values = old_values
        .iter()
        .map(|value| scope.root(Local::from_word(*value)))
        .collect::<Vec<Handle<'_, Word>>>();
    let carried_values = carried
        .iter()
        .map(|value| scope.root(Local::from_word(*value)))
        .collect::<Vec<Handle<'_, Word>>>();
    let previous_values = previous_values
        .into_iter()
        .map(|handle| scope.get(handle).as_word())
        .collect::<Vec<_>>();
    let old_class_word = scope.get(old_class).as_word();
    let previous = allocate_instance(
        scope.context_mut(),
        runtime,
        old_class_word,
        &previous_values,
    )?;
    let previous: Handle<'_, Word> = scope.root(Local::from_word(previous.as_word()));
    let carried = carried_values
        .into_iter()
        .map(|handle| scope.get(handle).as_word())
        .collect::<Vec<_>>();
    let target = Instance::from_word(scope.get(instance_handle).as_word());
    let new_class_word = scope.get(new_class).as_word();
    ncl_object::change_instance(
        scope.context_mut(),
        runtime,
        target,
        new_class_word,
        &carried,
    )?;
    Ok(previous)
}

/// CLHS CHANGE-CLASS: slots with the same name keep their values; the previous
/// state is passed to UPDATE-INSTANCE-FOR-DIFFERENT-CLASS.
fn change_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let instance_handle: Handle<'_, Word> = scope.root(Local::from_word(args.required(0)?));
    let initarg_locals = args
        .as_slice()
        .get(2..)
        .unwrap_or(&[])
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let initargs = scope.root_many(&initarg_locals);
    let designator = args.required(1)?;
    let new_class = resolve_class(scope.context_mut(), runtime, designator)?;
    // CLHS: given a name, CHANGE-CLASS calls itself with the class, so that
    // methods specialized on the metaclass apply.
    if new_class != designator {
        return change_class_to(
            &mut scope,
            runtime,
            instance_handle,
            new_class,
            &initargs,
            values,
        );
    }
    if !is_standard_class(scope.context(), new_class)? {
        return Err(type_error(
            scope.context_mut(),
            new_class,
            ObjectType::Instance,
        ));
    }
    let new_class: Handle<'_, Word> = scope.root(Local::from_word(new_class));
    let instance_word = scope.get(instance_handle).as_word();
    let instance = instance_argument(scope.context_mut(), instance_word)?;

    let old_class = ncl_object::instance_class(scope.context(), instance)?;
    // Conditions are instances too, but their class cannot be changed.
    if !is_standard_class(scope.context(), old_class)? {
        return Err(type_error(
            scope.context_mut(),
            instance_word,
            ObjectType::Instance,
        ));
    }
    let old_class: Handle<'_, Word> = scope.root(Local::from_word(old_class));
    let previous = replace_class(&mut scope, runtime, instance_handle, old_class, new_class)?;

    let mut arguments = scope.root_many(&[]);
    for handle in std::iter::once(previous)
        .chain(std::iter::once(instance_handle))
        .chain(initargs.iter().copied())
    {
        let word = scope.get(handle).as_word();
        arguments.push(&mut scope, Local::from_word(word));
    }
    call_common_lisp(
        &mut scope,
        runtime,
        "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS",
        &arguments,
        values,
    )?;
    values.clear();
    Ok(scope.get(instance_handle).as_word())
}

/// The default method initializes the slots that the previous class lacked.
fn update_for_different_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let previous_word = args.required(0)?;
    let current: Handle<'_, Word> = scope.root(Local::from_word(args.required(1)?));
    let initarg_locals = args
        .as_slice()
        .get(2..)
        .unwrap_or(&[])
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<_>>();
    let initargs = scope.root_many(&initarg_locals);
    instance_argument(scope.context_mut(), previous_word)?;
    let previous: Handle<'_, Word> = scope.root(Local::from_word(previous_word));
    let current_word = scope.get(current).as_word();
    let class = instance_argument(scope.context_mut(), current_word)?;
    let class = ncl_object::instance_class(scope.context(), class)?;
    let class: Handle<'_, Word> = scope.root(Local::from_word(class));
    let [previous_instance, current_instance] =
        [previous, current].map(|handle| scope.get(handle).as_word());
    let calls = [
        (
            "UPDATE-INSTANCE-FOR-DIFFERENT-CLASS",
            vec![previous_instance, current_instance],
        ),
        ("SHARED-INITIALIZE", vec![current_instance, Word::TRUE]),
    ];
    check_initargs(&mut scope, runtime, class, &initargs, calls)?;
    let current_word = scope.get(current).as_word();
    let instance = instance_argument(scope.context_mut(), current_word)?;
    let previous_instance = {
        let word = scope.get(previous).as_word();
        instance_argument(scope.context_mut(), word)?
    };
    let previous_class = ncl_object::instance_class(scope.context(), previous_instance)?;
    let previous_names = slot_names_of(
        scope.context(),
        &class_slots(scope.context(), previous_class)?,
    )?;
    let class = scope.get(class).as_word();
    let local_slots = class_slots(scope.context(), class)?
        .into_iter()
        .enumerate()
        .filter_map(|(index, slot)| match shared_cell(scope.context(), instance, index) {
            Ok(None) => Some(Ok(slot)),
            Ok(Some(_)) => None,
            Err(error) => Some(Err(error)),
        })
        .collect::<Result<Vec<_>, _>>()?;
    // CLHS 7.2: only added local slots are initialized.
    let added = slot_names_of(scope.context(), &local_slots)?
        .into_iter()
        .filter(|name| !previous_names.contains(name))
        .map(|name| scope.root(Local::from_word(name)))
        .collect::<Vec<Handle<'_, Word>>>();
    let mut names = scope.root_many(&[]);
    for handle in added {
        let word = scope.get(handle).as_word();
        names.push(&mut scope, Local::from_word(word));
    }
    let names = scope.make_list(runtime, &names)?;

    let mut arguments = scope.root_many(&[]);
    for handle in std::iter::once(current)
        .chain(std::iter::once(names))
        .chain(initargs.iter().copied())
    {
        let word = scope.get(handle).as_word();
        arguments.push(&mut scope, Local::from_word(word));
    }
    call_common_lisp(
        &mut scope,
        runtime,
        "SHARED-INITIALIZE",
        &arguments,
        values,
    )?;
    values.clear();
    Ok(Word::NIL)
}
