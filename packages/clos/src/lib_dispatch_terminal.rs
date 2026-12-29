fn clos_call_next_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let next_methods = args.required(0)?;
    let argument_list = args.required(1)?;
    if next_methods == Word::NIL {
        return Err(ObjectError::UndefinedFunction);
    }
    let caller = &mut BuiltinFunctionCaller;
    let arguments = form_elements(ctx, argument_list)?;
    let Some(original) = args.get(2) else {
        return invoke_continuation(
            ctx,
            runtime,
            next_methods,
            &arguments,
            argument_list,
            caller,
            values,
        );
    };
    let mut scope = Scope::new(ctx);
    let [next_methods, argument_list, original] =
        [next_methods, argument_list, original].map(|word| scope.root(Local::from_word(word)));
    let arguments = root_words(&mut scope, &arguments);
    require_same_applicable_methods(&mut scope, runtime, next_methods, original, &arguments)?;
    let [next_methods, argument_list] =
        [next_methods, argument_list].map(|handle| scope.get(handle).as_word());
    let arguments = handle_words(&scope, &arguments);
    invoke_continuation(
        scope.context_mut(),
        runtime,
        next_methods,
        &arguments,
        argument_list,
        caller,
        values,
    )
}

fn clos_next_method_p_builtin(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Ok(if args.required(0)? == Word::NIL {
        Word::NIL
    } else {
        Word::TRUE
    })
}

fn class_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<Word, ObjectError> {
    lookup_class_designator(ctx, runtime, value)?.ok_or(ObjectError::TypeError)
}

/// Resolves a class object or a class name in its package.
///
/// # Errors
/// Returns an object error for an invalid class designator.
pub fn lookup_class_designator(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    value: Word,
) -> Result<Option<Word>, ObjectError> {
    // NIL names the empty type and no class; the class of `nil` is NULL.
    if value == Word::NIL {
        return Ok(None);
    }
    if value == Word::TRUE {
        return Ok(runtime
            .class(ctx, "T")
            .filter(|class| !is_class_placeholder(*class)));
    }
    if matches!(classify_object(ctx, value), ObjectRef::SimpleVector(_)) {
        return if is_class_metaobject(ctx, runtime, value)? {
            Ok(Some(value))
        } else {
            Err(ObjectError::TypeError)
        };
    }
    if matches!(classify_object(ctx, value), ObjectRef::Symbol(_)) {
        let (qualified_name, name) = match runtime.structure_class_names(ctx, value) {
            Ok((qualified, name)) => (Some(qualified), name),
            Err(_) => (None, symbol_name_string(ctx, value)?),
        };
        // A removed name leaves a placeholder that must not hide the next key.
        let keys = [qualified_name, Some(name)]; // check-added-lines: allow(index) Array literal, not indexing.
        for key in keys.into_iter().flatten() {
            if let Some(class) = runtime.class(ctx, &key)
                && !is_class_placeholder(class)
            {
                let hidden = is_unnamed_structure_class(ctx, runtime, value, class)?;
                return Ok((!hidden).then_some(class));
            }
        }
        return Ok(None);
    }
    Err(ObjectError::TypeError)
}

/// Whether `class` is the class of a DEFSTRUCT form named `name` that has
/// expanded but has not been evaluated: `%CLOS-NAME-STRUCTURE-CLASS` registers
/// the name with its package.
fn is_unnamed_structure_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    class: Word,
) -> Result<bool, ObjectError> {
    if !matches!(classify_object(ctx, class), ObjectRef::SimpleVector(_))
        || simple_vector_length(ctx, class)? <= CLASS_PROPER_NAME
        || simple_vector_ref(ctx, class, CLASS_KIND)? != Word::fixnum(1)
        || simple_vector_ref(ctx, class, CLASS_PROPER_NAME)? != name
    {
        return Ok(false);
    }
    let qualified_name = runtime.structure_class_name(ctx, name)?;
    Ok(runtime.class(ctx, &qualified_name).is_none())
}

fn is_class_placeholder(class: Word) -> bool {
    class == Word::UNBOUND || class == Word::fixnum(1) // check-added-lines: allow(unbound) class registry placeholders
}

fn string_word_to_string(ctx: &ThreadContext, word: Word) -> Result<String, ObjectError> {
    let length = ncl_object::string_length(ctx, word)?;
    (0..length)
        .map(|index| ncl_object::string_ref(ctx, word, index))
        .collect()
}

fn find_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    if name != Word::TRUE
        && name != Word::NIL
        && !matches!(classify_object(ctx, name), ObjectRef::Symbol(_))
    {
        ctx.set_pending_lisp_error(ncl_object::LispError::TypeError {
            datum: name,
            expected: ObjectType::Symbol,
        });
        return Err(ObjectError::TypeError);
    }
    match lookup_class_designator(ctx, runtime, name)? {
        Some(class) => Ok(class),
        None if args.get(1).unwrap_or(Word::TRUE) == Word::NIL => Ok(Word::NIL),
        None => Err(ObjectError::TypeError),
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "Test setup must stop immediately when runtime registration fails."
)]
mod tests {
    include!("dispatch_tests.rs");
}
