include!("lib_dispatch_helpers.rs");
include!("lib_dispatch_call.rs");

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

fn dispatch_cached_initialization(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    default_name: &'static str,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let arguments = root_words(&mut scope, args.as_slice());
    let identifier = BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    let symbol = match runtime.builtin_symbol(identifier) {
        Some(symbol) => scope.root(Local::from_word(symbol)),
        None => scope.intern(runtime, COMMON_LISP, name)?,
    };
    let selected = cached_initialization_call(&mut scope, runtime, symbol, &arguments, matches!(name, "MAKE-INSTANCE" | "ALLOCATE-INSTANCE"))?;
    if let Some(selected) = selected {
        return invoke_initialization_selection(&mut scope, runtime, selected, &arguments, default_name, values);
    }
    if let Some(result) = dispatch_uncached_initialization(&mut scope, runtime, symbol, &arguments, default_name, values)? {
        return Ok(result);
    }
    let argument_list = scope.make_list(runtime, &arguments)?;
    let words = [scope.get(symbol).as_word(), scope.get(argument_list).as_word()];
    clos_dispatch_builtin(scope.context_mut(), runtime, &BuiltinArgs::new(&words), values)
}

fn cached_initialization_call<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    symbol: Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    prefer_class: bool,
) -> Result<Option<SelectedCall>, ObjectError> {
    let words = handle_words(scope, arguments);
    let prepared = if prefer_class && words.first().is_some_and(|word| {
        matches!(classify_object(scope.context(), *word), ObjectRef::SimpleVector(_))
    }) {
        selector_classes(scope, runtime, arguments, 1).ok()
    } else {
        None
    };
    let classes = prepared.as_ref().map(|classes| handle_words(scope, classes));
    let words = handle_words(scope, arguments);
    let symbol_word = scope.get(symbol).as_word();
    let first = cached_call(scope.context_mut(), symbol_word, &words, classes.as_deref())?;
    let selected = match first {
        CacheLookup::Found(call) => Some(call),
        CacheLookup::NeedsClasses(count) => {
            let classes = selector_classes(scope, runtime, arguments, count)?;
            let words = handle_words(scope, arguments);
            let classes = handle_words(scope, &classes);
            let symbol_word = scope.get(symbol).as_word();
            match cached_call(scope.context_mut(), symbol_word, &words, Some(&classes))? {
                CacheLookup::Found(call) => Some(call),
                CacheLookup::Missing | CacheLookup::NeedsClasses(_) => None,
            }
        }
        CacheLookup::Missing => None,
    };
    Ok(selected)
}

fn invoke_initialization_selection<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    selected: SelectedCall,
    arguments: &ncl_object::HandleVec<'ctx>,
    default_name: &'static str,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    if let SelectedCall::Method { function, next: Word::NIL, builtin: true } = selected
        && runtime.builtin_identifier(scope.context(), FunctionObject::try_from(function)?)
            == Some(BuiltinIdentifier::new(BuiltinPackage::NclMop, BuiltinName::new(default_name)))
    {
        let implementation = runtime.builtin_implementation(scope.context(), FunctionObject::try_from(function)?)
            .ok_or(ObjectError::UndefinedFunction)?;
        let words = handle_words(scope, arguments);
        return (implementation.function)(scope.context_mut(), runtime, &BuiltinArgs::new(&words), values);
    }
    let selected = match selected {
        SelectedCall::Method { function, next, builtin } => {
            let function: Handle<'_, Word> = scope.root(Local::from_word(function));
            let next: Handle<'_, Word> = scope.root(Local::from_word(next));
            let list = scope.make_list(runtime, arguments)?;
            let call = SelectedCall::Method { function: scope.get(function).as_word(), next: scope.get(next).as_word(), builtin };
            (call, list)
        }
        SelectedCall::Core(core) => {
            let core: Handle<'_, Word> = scope.root(Local::from_word(core));
            let list = scope.make_list(runtime, arguments)?;
            (SelectedCall::Core(scope.get(core).as_word()), list)
        }
    };
    let words = handle_words(scope, arguments);
    let list = scope.get(selected.1).as_word();
    invoke_selected_call(scope.context_mut(), runtime, selected.0, &words, list, &mut BuiltinFunctionCaller, values)
}

fn dispatch_uncached_initialization<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    default_name: &'static str,
    values: &mut MultipleValues,
) -> Result<Option<Word>, ObjectError> {
    if !has_method_registry(scope, runtime, name)? { return Ok(None); }
    let state = dispatch_state(scope, runtime, name)?;
    let registry = method_registry(scope, runtime, name)?;
    let entries = dispatch_list_to_handles(scope, registry)?;
    check_generic_call(scope, runtime, name, arguments, &entries)?;
    let (combination, order, _) = generic_method_combination(scope, runtime, name)?;
    let helper_key = scope.intern(runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    if symbol_plist_property(scope, combination, helper_key)?
        .is_some_and(|value| scope.get(value).as_word() != Word::NIL)
        || dispatch_combination_kind(scope, runtime, combination)? != MethodCombination::Standard
    {
        return Ok(None);
    }
    let applicable = lib_dispatch_selection::applicable_entries(scope, runtime, name, arguments, &entries)?;
    let groups = lib_dispatch_selection::collect_applicable_methods(scope, runtime, combination, MethodCombination::Standard, order, applicable)?;
    if groups.primary.is_empty() { return Ok(None); }
    let before = root_words(scope, &groups.before);
    let primary = methods_with_generic_name(scope, &groups.primary, name);
    let after = root_words(scope, &groups.after);
    let around = root_words(scope, &groups.around);
    let single_builtin = if before.is_empty() && after.is_empty() && around.is_empty() && groups.primary.len() == 1 {
        let function = *primary.as_slice().first().ok_or(ObjectError::Layout)?;
        is_builtin_method(scope.context(), runtime, scope.get(function).as_word())?.then_some(function)
    } else {
        None
    };
    let continuation = match dispatch_continuation(scope, runtime, combination, &before, &primary, &after, &around) {
        Ok(continuation) => continuation,
        Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) if single_builtin.is_some() => {
            let function = scope.get(single_builtin.ok_or(ObjectError::Layout)?).as_word();
            let selected = SelectedCall::Method { function, next: Word::NIL, builtin: true };
            return invoke_initialization_selection(scope, runtime, selected, arguments, default_name, values).map(Some);
        }
        Err(error) => return Err(error),
    };
    if combination_is_cacheable(scope, runtime, combination, MethodCombination::Standard)? {
        match cache_continuation(scope, runtime, name, arguments, &entries, &state, continuation) {
            Ok(()) => {}
            Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) if single_builtin.is_some() => {
                let function = scope.get(single_builtin.ok_or(ObjectError::Layout)?).as_word();
                let selected = SelectedCall::Method { function, next: Word::NIL, builtin: true };
                return invoke_initialization_selection(scope, runtime, selected, arguments, default_name, values).map(Some);
            }
            Err(error) => return Err(error),
        }
    }
    let continuation = scope.get(continuation).as_word();
    let selected = selected_call(scope.context(), runtime, continuation)?;
    invoke_initialization_selection(scope, runtime, selected, arguments, default_name, values).map(Some)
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
    let most_specific_first = existing_or_intern(scope, runtime, "KEYWORD", "MOST-SPECIFIC-FIRST")?;
    let most_specific_last = existing_or_intern(scope, runtime, "KEYWORD", "MOST-SPECIFIC-LAST")?;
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
