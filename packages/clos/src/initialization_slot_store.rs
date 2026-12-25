/// The cell holding a class-allocated slot: the fourth field of its descriptor.
fn shared_cell(
    ctx: &ThreadContext,
    instance: Instance,
    index: usize,
) -> Result<Option<Word>, ObjectError> {
    let class = ncl_object::instance_class(ctx, instance)?;
    let slots = class_slot_vector(ctx, class)?;
    if let Some(slot) = vector_element(ctx, slots, index) {
        return Ok(descriptor_cell(ctx, slot));
    }
    if slots != Word::NIL {
        simple_vector_length(ctx, slots)?;
    }
    Ok(None)
}

/// `shared_cell` for the slot that `slot` describes.
fn descriptor_cell(ctx: &ThreadContext, slot: Word) -> Option<Word> {
    vector_element(ctx, slot, 3)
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
) -> Result<HandleVec<'scope, Word>, ObjectError> {
    let supplied = supplied
        .iter()
        .copied()
        .map(Local::from_word)
        .collect::<Vec<Local<'_, Word>>>();
    let mut result = scope.root_many(&supplied);
    let defaults = default_initargs(scope, runtime, class)?;
    let defaults = scope.get(defaults).as_word();
    if defaults == Word::NIL {
        return Ok(result);
    }
    let defaults = slot_name_words(scope.context(), defaults)?
        .into_iter()
        .map(|entry| scope.root(Local::from_word(entry)))
        .collect::<Vec<Handle<'scope, Word>>>();
    for entry in defaults {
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
        // check-added-lines: allow(index) Array literal, not indexing.
        for handle in [key, value] {
            let word = scope.get(handle).as_word();
            result.push(scope, Local::from_word(word));
        }
    }
    Ok(result)
}

/// The `(initarg . initfunction)` entries of the class precedence list, the most
/// specific class first.
///
/// # Errors
/// Returns a type error for a class that MAKE-INSTANCE makes no instance of.
fn default_initargs<'scope>(
    scope: &mut Scope<'scope>,
    runtime: &Runtime,
    class: Handle<'scope, Word>,
) -> Result<Handle<'scope, Word>, ObjectError> {
    let kind = "%CLOS-DEFAULT-INITARGS";
    ncl_clos::class_memo(scope, runtime, kind, &[], class, |scope| {
        let class_word = scope.get(class).as_word();
        if !ncl_clos::mop::class_is_instantiable(scope.context(), class_word)? {
            let expected = ObjectType::Instance;
            return Err(type_error(scope.context_mut(), class_word, expected));
        }
        let ctx = scope.context();
        let mut entries = Vec::new();
        for ancestor in ncl_clos::mop::class_precedence_order(ctx, class_word)? {
            if matches!(classify_object(ctx, ancestor), ObjectRef::SimpleVector(_))
                && simple_vector_length(ctx, ancestor)? > CLASS_DEFAULT_INITARGS
            {
                let defaults = simple_vector_ref(ctx, ancestor, CLASS_DEFAULT_INITARGS)?;
                entries.extend(slot_name_words(ctx, defaults)?);
            }
        }
        let entries = entries
            .into_iter()
            .map(Local::from_word)
            .collect::<Vec<_>>();
        let entries = scope.root_many(&entries);
        scope.make_list(runtime, &entries)
    })
}
