include!("lib_dispatch_helpers.rs");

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

#[expect(
    clippy::too_many_arguments,
    reason = "The call keeps rooted arguments, continuation, caller, and result values explicit."
)]
fn call_method<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    next: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let function_word = scope.get(function).as_word();
    let function_object = FunctionObject::try_from(function_word)?;
    let mut call_args = scope.root_many(&[]);
    if runtime
        .builtin_descriptor(scope.context(), function_object)
        .is_none()
    {
        dispatch_push_handle(scope, &mut call_args, next);
        dispatch_push_handle(scope, &mut call_args, argument_list);
    }
    for argument in arguments.iter().copied() {
        dispatch_push_handle(scope, &mut call_args, argument);
    }
    scope.call_function(runtime, function, &call_args, caller, values)
}

fn invoke_core<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    effective_method: EffectiveMethod<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let method_word = scope.get(effective_method).as_word();
    let combination = scope.root(Local::from_word(simple_vector_ref(
        scope.context(),
        method_word,
        1,
    )?));
    let before = scope.root(Local::from_word(simple_vector_ref(
        scope.context(),
        method_word,
        2,
    )?));
    let primary = scope.root(Local::from_word(simple_vector_ref(
        scope.context(),
        method_word,
        3,
    )?));
    let after = scope.root(Local::from_word(simple_vector_ref(
        scope.context(),
        method_word,
        4,
    )?));
    let combination_kind = dispatch_combination_kind(scope, runtime, combination)?;
    let before = dispatch_list_to_handles(scope, before)?;
    let primary = dispatch_list_to_handles(scope, primary)?;
    let after = dispatch_list_to_handles(scope, after)?;
    // Only standard combination leaves a next method, which needs the name.
    let primary = if combination_kind == MethodCombination::Standard {
        primary
    } else {
        methods_only(scope, &primary)
    };
    let short_combination = match combination_kind {
        MethodCombination::Standard => {
            return lib_dispatch_effective_methods::invoke_standard_effective_method(
                scope,
                runtime,
                &before,
                &primary,
                &after,
                arguments,
                argument_list,
                caller,
                values,
            );
        }
        MethodCombination::And => lib_dispatch_effective_methods::ShortMethodCombination::And,
        MethodCombination::Or => lib_dispatch_effective_methods::ShortMethodCombination::Or,
        MethodCombination::Progn => lib_dispatch_effective_methods::ShortMethodCombination::Progn,
        MethodCombination::Plus => lib_dispatch_effective_methods::ShortMethodCombination::Plus,
        MethodCombination::Append => lib_dispatch_effective_methods::ShortMethodCombination::Append,
        MethodCombination::List => lib_dispatch_effective_methods::ShortMethodCombination::List,
        MethodCombination::Max => lib_dispatch_effective_methods::ShortMethodCombination::Max,
        MethodCombination::Min => lib_dispatch_effective_methods::ShortMethodCombination::Min,
        MethodCombination::Nconc => lib_dispatch_effective_methods::ShortMethodCombination::Nconc,
        MethodCombination::CustomShort => {
            return lib_dispatch_effective_methods::invoke_custom_short_effective_method(
                scope,
                runtime,
                combination,
                &primary,
                arguments,
                argument_list,
                caller,
                values,
            );
        }
    };
    lib_dispatch_effective_methods::invoke_short_effective_method(
        scope,
        runtime,
        short_combination,
        combination,
        &primary,
        arguments,
        argument_list,
        caller,
        values,
    )
}

fn invoke_continuation<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    continuation: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let value = scope.get(continuation).as_word();
    if matches!(
        classify_object(scope.context(), value),
        ObjectRef::SimpleVector(_)
    ) {
        return invoke_core(
            scope,
            runtime,
            continuation,
            arguments,
            argument_list,
            caller,
            values,
        );
    }
    if value == Word::NIL {
        return Err(ObjectError::UndefinedFunction);
    }
    let function = car(scope.context(), value)?;
    let function = scope.root(Local::from_word(function));
    if matches!(
        classify_object(scope.context(), scope.get(function).as_word()),
        ObjectRef::SimpleVector(_)
    ) {
        return invoke_core(
            scope,
            runtime,
            function,
            arguments,
            argument_list,
            caller,
            values,
        );
    }
    let next = next_continuation(scope.context(), value)?;
    let next = scope.root(Local::from_word(next));
    call_method(
        scope,
        runtime,
        function,
        arguments,
        argument_list,
        next,
        caller,
        values,
    )
}

/// The continuation that calls the methods of the groups: a `:CLOS-CORE` vector,
/// or the around methods and then that vector.
fn dispatch_continuation<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    before: &ncl_object::HandleVec<'ctx>,
    primary: &ncl_object::HandleVec<'ctx>,
    after: &ncl_object::HandleVec<'ctx>,
    around: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let before_list = scope.make_list(runtime, before)?;
    let primary_list = scope.make_list(runtime, primary)?;
    let after_list = scope.make_list(runtime, after)?;
    let tag = scope.intern(runtime, "KEYWORD", "CLOS-CORE")?;
    let mut marker_values = scope.root_many(&[]);
    // check-added-lines: allow(index) Array literal, not indexing.
    for value in [tag, combination, before_list, primary_list, after_list] {
        dispatch_push_handle(scope, &mut marker_values, value);
    }
    let marker = scope.make_simple_vector(runtime, &marker_values)?;
    if around.is_empty() {
        return Ok(marker);
    }
    let mut methods = scope.root_many(&[]);
    for function in around.iter().copied() {
        dispatch_push_handle(scope, &mut methods, function);
    }
    dispatch_push_handle(scope, &mut methods, marker);
    scope.make_list(runtime, &methods)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Method-combination dispatch needs each before, primary, after, and around sequence separately."
)]
fn invoke_dispatch<'ctx, C: ncl_object::FunctionCaller>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    before: &ncl_object::HandleVec<'ctx>,
    primary: &ncl_object::HandleVec<'ctx>,
    after: &ncl_object::HandleVec<'ctx>,
    around: &ncl_object::HandleVec<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    argument_list: ncl_object::Handle<'ctx>,
    caller: &mut C,
    values: &mut MultipleValues,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let continuation =
        dispatch_continuation(scope, runtime, combination, before, primary, after, around)?;
    invoke_continuation(
        scope,
        runtime,
        continuation,
        arguments,
        argument_list,
        caller,
        values,
    )
}

fn clos_dispatch_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.root(Local::from_word(args.required(0)?));
    let argument_list = scope.root(Local::from_word(args.required(1)?));
    let arguments = dispatch_list_to_handles(&mut scope, argument_list)?;
    if let Some(continuation) = cached_continuation(&mut scope, runtime, name, &arguments)? {
        let mut caller = BuiltinFunctionCaller;
        let result = invoke_continuation(
            &mut scope,
            runtime,
            continuation,
            &arguments,
            argument_list,
            &mut caller,
            values,
        )?;
        return Ok(scope.get(result).as_word());
    }
    dispatch_uncached(&mut scope, runtime, name, &arguments, argument_list, values)
}

/// Selects the methods of a call that has no dispatch cache entry, calls them
/// and, for the standard combination, stores them.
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
    if combination_kind == MethodCombination::Standard {
        // Without other groups, the primary methods are a continuation already.
        let continuation = if before.is_empty() && after.is_empty() && around.is_empty() {
            scope.make_list(runtime, &primary)?
        } else {
            dispatch_continuation(
                scope,
                runtime,
                combination,
                &before,
                &primary,
                &after,
                &around,
            )?
        };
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
    let mut caller = BuiltinFunctionCaller;
    let result = invoke_dispatch(
        scope,
        runtime,
        combination,
        &before,
        &primary,
        &after,
        &around,
        arguments,
        argument_list,
        &mut caller,
        values,
    )?;
    Ok(scope.get(result).as_word())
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
