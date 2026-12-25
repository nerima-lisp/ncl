include!("lib_dispatch_helpers.rs");
include!("lib_dispatch_call.rs");

fn clos_ensure_initialization_base_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.root(Local::from_word(args.required(0)?));
    let name_word = scope.get(name).as_word();
    if !is_initialization_base_name(&mut scope, runtime, name)? {
        return Ok(name_word);
    }
    let arity = initialization_base_arity(&mut scope, runtime, name)?;
    if has_method_registry(&mut scope, runtime, name)? {
        return Ok(name_word);
    }
    let function = symbol_function(scope.context(), name_word)?;
    // check-added-lines: allow(unbound) absent function cells use this marker
    if function == Word::UNBOUND {
        return Err(ObjectError::UndefinedFunction);
    }
    let specializers = initialization_specializers(&mut scope, runtime, arity)?;
    let function = scope.root(Local::from_word(function));
    let qualifier = scope.root(Local::from_word(Word::NIL));
    let method = allocate_standard_method(&mut scope, runtime)?;
    let qualifier_list = scope.root(Local::from_word(Word::NIL));
    let origin = scope.root(Local::from_word(Word::NIL));
    let unknown = scope.root(Local::from_word(Word::TRUE));
    let entry = method_registry_entry(
        &mut scope,
        runtime,
        specializers,
        qualifier,
        function,
        method,
        qualifier_list,
        origin,
        unknown,
    )?;
    let registry = {
        let mut values = scope.root_many(&[]);
        dispatch_push_handle(&mut scope, &mut values, entry);
        scope.make_list(runtime, &values)?
    };
    set_method_registry(&mut scope, runtime, name, registry)?;
    let generic_function_word = symbol_function(scope.context(), scope.get(name).as_word())?;
    let generic_function = scope.root(Local::from_word(generic_function_word));
    set_generic_function_mapping(&mut scope, runtime, generic_function, name)?;
    set_generic_required_arity(&mut scope, runtime, name, arity)?;
    Ok(name_word)
}

fn clos_add_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.root(Local::from_word(args.required(0)?));
    let encoded = scope.root(Local::from_word(args.required(1)?));
    let (specializers, qualifier, qualifier_list, origin, lambda_list) =
        method_definition_parts(&mut scope, runtime, encoded)?;
    let specializers = specializers_with_classes(&mut scope, runtime, specializers)?;
    let function = scope.root(Local::from_word(
        FunctionObject::try_from(args.required(2)?)?.as_word(),
    ));
    // TRACE may have put a wrapper in the function cell of a known generic function.
    if !generic_function_registered_for_name(&mut scope, runtime, name)? {
        let generic_function_word = symbol_function(scope.context(), scope.get(name).as_word())?;
        let generic_function = scope.root(Local::from_word(generic_function_word));
        set_generic_function_mapping(&mut scope, runtime, generic_function, name)?;
    }
    if generic_required_arity(&mut scope, runtime, name)?.is_none() {
        let arity = dispatch_list_to_handles(&mut scope, specializers)?.len();
        set_generic_required_arity(&mut scope, runtime, name, arity)?;
    }
    let method = allocate_standard_method(&mut scope, runtime)?;
    let entry = method_registry_entry(
        &mut scope,
        runtime,
        specializers,
        qualifier,
        function,
        method,
        qualifier_list,
        origin,
        lambda_list,
    )?;
    install_method_entry(&mut scope, runtime, name, entry)?;
    Ok(scope.get(method).as_word())
}

fn clos_dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    let argument_list = args.required(1)?;
    let arguments = form_elements(ctx, argument_list)?;
    let caller = &mut BuiltinFunctionCaller;
    let lookup = cached_call(ctx, name, &arguments, None)?;
    if let CacheLookup::Found(call) = lookup {
        return invoke_selected_call(
            ctx,
            runtime,
            call,
            &arguments,
            argument_list,
            caller,
            values,
        );
    }
    let mut scope = Scope::new(ctx);
    let name = scope.root(Local::from_word(name));
    let argument_list = scope.root(Local::from_word(argument_list));
    let arguments = root_words(&mut scope, &arguments);
    if let CacheLookup::NeedsClasses(count) = lookup {
        let classes = selector_classes(&mut scope, runtime, &arguments, count)?;
        let [name, list] = [name, argument_list].map(|handle| scope.get(handle).as_word());
        let words = handle_words(&scope, &arguments);
        let classes = handle_words(&scope, &classes);
        let ctx = scope.context_mut();
        if let CacheLookup::Found(call) = cached_call(ctx, name, &words, Some(&classes))? {
            return invoke_selected_call(ctx, runtime, call, &words, list, caller, values);
        }
    }
    dispatch_uncached(&mut scope, runtime, name, &arguments, argument_list, values)
}

/// Selects the methods of a call that has no dispatch cache entry, stores them
/// when `combination_is_cacheable`, and calls them.
fn dispatch_uncached<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if !has_method_registry(scope, runtime, name)? {
        return Err(ObjectError::UndefinedFunction);
    }
    let state = dispatch_state(scope, runtime, name)?;
    let registry = method_registry(scope, runtime, name)?;
    let entries = dispatch_list_to_handles(scope, registry)?;
    check_generic_call(scope, runtime, name, arguments, &entries)?;
    let (combination, order, combination_options) =
        generic_method_combination(scope, runtime, name)?;
    let combination_name = scope.root(Local::from_word(scope.get(combination).as_word()));
    let custom_dispatch = lib_dispatch_custom::CustomMethodCombinationDispatch {
        generic_name: name,
        combination_name,
        combination_options,
        arguments,
        argument_list,
    };
    if let Some(result) = lib_dispatch_custom::dispatch_custom_method_combination(
        scope,
        runtime,
        &custom_dispatch,
        values,
    )? {
        return Ok(scope.get(result).as_word());
    }
    let combination_kind = dispatch_combination_kind(scope, runtime, combination)?;
    let most_specific_first = scope.intern(runtime, "KEYWORD", "MOST-SPECIFIC-FIRST")?;
    let most_specific_last = scope.intern(runtime, "KEYWORD", "MOST-SPECIFIC-LAST")?;
    if combination_kind != MethodCombination::Standard
        && scope.get(order).as_word() != scope.get(most_specific_first).as_word()
        && scope.get(order).as_word() != scope.get(most_specific_last).as_word()
    {
        return Err(ObjectError::TypeError);
    }
    let applicable =
        lib_dispatch_selection::applicable_entries(scope, runtime, name, arguments, &entries)?;
    let groups = lib_dispatch_selection::collect_applicable_methods(
        scope,
        runtime,
        combination,
        combination_kind,
        order,
        applicable,
    )?;
    if groups.primary.is_empty() {
        return invoke_without_primary_method(scope, runtime, name, arguments, &groups, values);
    }
    let before = root_words(scope, &groups.before);
    let primary = methods_with_generic_name(scope, &groups.primary, name);
    let after = root_words(scope, &groups.after);
    let around = root_words(scope, &groups.around);
    let continuation = dispatch_continuation(
        scope,
        runtime,
        combination,
        &before,
        &primary,
        &after,
        &around,
    )?;
    if combination_is_cacheable(scope, runtime, combination, combination_kind)? {
        cache_continuation(
            scope,
            runtime,
            name,
            arguments,
            &entries,
            &state,
            continuation,
        )?;
    }
    let [continuation, argument_list] =
        [continuation, argument_list].map(|handle| scope.get(handle).as_word());
    let arguments = handle_words(scope, arguments);
    invoke_continuation(
        scope.context_mut(),
        runtime,
        continuation,
        &arguments,
        argument_list,
        &mut BuiltinFunctionCaller,
        values,
    )
}

fn invoke_without_primary_method<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    generic_name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    groups: &lib_dispatch_selection::ApplicableMethods,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if !groups.before.is_empty() || !groups.after.is_empty() || !groups.around.is_empty() {
        return Err(ObjectError::UndefinedFunction);
    }
    let generic_function_word =
        symbol_function(scope.context(), scope.get(generic_name).as_word())?;
    let generic_function = scope.root(Local::from_word(generic_function_word));
    let mut caller = BuiltinFunctionCaller;
    let result = lib_dispatch_custom::invoke_no_applicable_method(
        scope,
        runtime,
        generic_function,
        arguments,
        &mut caller,
        values,
    )?;
    Ok(scope.get(result).as_word())
}

include!("lib_dispatch_terminal.rs");
