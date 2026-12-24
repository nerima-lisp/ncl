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
        let initarg = if length > 1 {
            simple_vector_ref(scope.context(), slot, 1)?
        } else {
            Word::NIL
        };
        let key = if initarg == Word::NIL {
            slot_name
        } else {
            initarg
        };
        let initarg_words = scope
            .get_many(initargs)
            .into_iter()
            .map(Local::as_word)
            .collect::<Vec<_>>();
        let target = Instance::from_word(scope.get(instance).as_word());
        if let Some(value) = InitArgList::parse(&initarg_words)?.value_for(key) {
            write_slot(scope.context_mut(), target, index, value.0)?;
            continue;
        }
        if length <= 2 || !read_slot(scope.context(), target, index)?.is_unbound() {
            continue;
        }
        let initfunction = simple_vector_ref(scope.context(), slot, 2)?;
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
