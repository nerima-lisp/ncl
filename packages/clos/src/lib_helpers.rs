fn form_elements(ctx: &ThreadContext, mut form: Word) -> Result<Vec<Word>, ObjectError> {
    let mut result = Vec::new();
    while form != Word::NIL {
        if !form.is_cons() {
            return Err(ObjectError::TypeError);
        }
        result.push(ncl_object::car(ctx, form)?);
        form = ncl_object::cdr(ctx, form)?;
    }
    Ok(result)
}

fn symbol_name_string(ctx: &ThreadContext, symbol: Word) -> Result<String, ObjectError> {
    string_text(ctx, ncl_object::symbol_name(ctx, symbol)?)
}

fn string_text(ctx: &ThreadContext, string: Word) -> Result<String, ObjectError> {
    let length = ncl_object::string_length(ctx, string)?;
    (0..length)
        .map(|index| ncl_object::string_ref(ctx, string, index))
        .collect()
}

fn push_helper_handle<'ctx>(
    scope: &mut Scope<'ctx>,
    values: &mut ncl_object::HandleVec<'ctx>,
    handle: ncl_object::Handle<'ctx>,
) {
    let local = Local::from_word(scope.get(handle).as_word());
    values.push(scope, local);
}

fn quoted<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    value: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let quote = scope.intern(runtime, COMMON_LISP, "QUOTE")?;
    let mut values = scope.root_many(&[]);
    push_helper_handle(scope, &mut values, quote);
    push_helper_handle(scope, &mut values, value);
    scope.make_list(runtime, &values)
}

fn make_progn<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    forms: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let progn = scope.intern(runtime, COMMON_LISP, "PROGN")?;
    let mut values = scope.root_many(&[]);
    push_helper_handle(scope, &mut values, progn);
    for form in forms.iter().copied() {
        push_helper_handle(scope, &mut values, form);
    }
    scope.make_list(runtime, &values)
}

#[expect(
    clippy::too_many_arguments,
    reason = "The registry entry serializes each distinct method descriptor field in order."
)]
fn method_registry_entry<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    specializers: ncl_object::Handle<'ctx>,
    qualifier: ncl_object::Handle<'ctx>,
    function: ncl_object::Handle<'ctx>,
    method: ncl_object::Handle<'ctx>,
    qualifier_list: ncl_object::Handle<'ctx>,
    origin: ncl_object::Handle<'ctx>,
    lambda_list: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let mut values = scope.root_many(&[]);
    push_helper_handle(scope, &mut values, specializers);
    push_helper_handle(scope, &mut values, qualifier);
    push_helper_handle(scope, &mut values, function);
    push_helper_handle(scope, &mut values, method);
    push_helper_handle(scope, &mut values, qualifier_list);
    push_helper_handle(scope, &mut values, origin);
    push_helper_handle(scope, &mut values, lambda_list);
    let entry = scope.make_list(runtime, &values)?;
    let target = Instance::from_word(scope.get(method).as_word());
    let entry_word = scope.get(entry).as_word();
    slot_set(scope.context_mut(), target, METHOD_ENTRY_SLOT, entry_word)?;
    Ok(entry)
}

fn symbol_plist_property<'ctx>(
    scope: &mut Scope<'ctx>,
    name: ncl_object::Handle<'ctx>,
    key: ncl_object::Handle<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let name_word = scope.get(name).as_word();
    let key_word = scope.get(key).as_word();
    let mut plist = ncl_object::symbol_plist(scope.context(), name_word)?;
    while plist != Word::NIL {
        let indicator = ncl_object::car(scope.context(), plist)?;
        let value_cell = ncl_object::cdr(scope.context(), plist)?;
        if !value_cell.is_cons() {
            return Err(ObjectError::TypeError);
        }
        if indicator == key_word {
            let value = ncl_object::car(scope.context(), value_cell)?;
            return Ok(Some(scope.root(Local::from_word(value))));
        }
        plist = ncl_object::cdr(scope.context(), value_cell)?;
    }
    Ok(None)
}

fn set_symbol_plist_property<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    key: ncl_object::Handle<'ctx>,
    value: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let name_word = scope.get(name).as_word();
    let key_word = scope.get(key).as_word();
    let value_word = scope.get(value).as_word();
    let old_plist = scope.root(Local::from_word(ncl_object::symbol_plist(
        scope.context(),
        name_word,
    )?));
    let mut plist = scope.get(old_plist).as_word();
    while plist != Word::NIL {
        let indicator = ncl_object::car(scope.context(), plist)?;
        let value_cell = ncl_object::cdr(scope.context(), plist)?;
        if !value_cell.is_cons() {
            return Err(ObjectError::TypeError);
        }
        if indicator == key_word {
            return ncl_object::rplaca(scope.context_mut(), value_cell, value_word).map(|_| ());
        }
        plist = ncl_object::cdr(scope.context(), value_cell)?;
    }
    let value_cell = scope.make_cons(runtime, value, old_plist)?;
    let new_plist = scope.make_cons(runtime, key, value_cell)?;
    let name_word = scope.get(name).as_word();
    let plist_word = scope.get(new_plist).as_word();
    ncl_object::set_symbol_plist(scope.context_mut(), name_word, plist_word)
}

fn method_registry<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let key = method_registry_key(scope, runtime)?;
    if let Some(registry) = symbol_plist_property(scope, name, key)? {
        return Ok(registry);
    }
    Ok(scope.root(Local::from_word(Word::NIL)))
}

fn has_method_registry<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<bool, ObjectError> {
    let key = method_registry_key(scope, runtime)?;
    Ok(symbol_plist_property(scope, name, key)?.is_some())
}

fn set_method_registry<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    registry: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let key = method_registry_key(scope, runtime)?;
    set_symbol_plist_property(scope, runtime, name, key, registry)?;
    let cache = scope.intern(runtime, "NCL", DISPATCH_CACHE_KEY_NAME)?;
    let empty = scope.root(Local::from_word(Word::NIL));
    set_symbol_plist_property(scope, runtime, name, cache, empty)
}

fn method_registry_key<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    scope.intern(runtime, "NCL", METHOD_REGISTRY_KEY_NAME)
}

fn generic_method_combination<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<
    (
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
    ),
    ObjectError,
> {
    let key = scope.intern(runtime, "NCL", METHOD_COMBINATION_KEY_NAME)?;
    if let Some(encoded) = symbol_plist_property(scope, name, key)? {
        let fields = scope.list_to_handle_vec(Local::from_word(scope.get(encoded).as_word()))?;
        if fields.len() != 3 {
            return Err(ObjectError::TypeError);
        }
        let combination = *fields.as_slice().first().ok_or(ObjectError::TypeError)?;
        let order = *fields.as_slice().get(1).ok_or(ObjectError::TypeError)?;
        let options = *fields.as_slice().get(2).ok_or(ObjectError::TypeError)?;
        return Ok((combination, order, options));
    }
    let standard = existing_or_intern(scope, runtime, COMMON_LISP, "STANDARD")?;
    let order = existing_or_intern(scope, runtime, "KEYWORD", "MOST-SPECIFIC-FIRST")?;
    let options = scope.root(Local::from_word(Word::NIL));
    Ok((standard, order, options))
}

fn method_definition_parts<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    encoded: ncl_object::Handle<'ctx>,
) -> Result<
    (
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
        ncl_object::Handle<'ctx>,
    ),
    ObjectError,
> {
    let encoded_local = Local::from_word(scope.get(encoded).as_word());
    let fields = scope.list_to_handle_vec(encoded_local)?;
    let tag = scope.intern(runtime, "NCL", "*CLOS-METHOD-DEFINITION*")?;
    if fields
        .as_slice()
        .first()
        .is_some_and(|field| scope.get(*field).as_word() == scope.get(tag).as_word())
    {
        let qualifier = *fields.as_slice().get(1).ok_or(ObjectError::TypeError)?;
        let qualifier_list = *fields.as_slice().get(2).ok_or(ObjectError::TypeError)?;
        let specializers = *fields.as_slice().get(3).ok_or(ObjectError::TypeError)?;
        let default_origin = scope.root(Local::from_word(Word::NIL));
        let origin = fields.as_slice().get(4).copied().unwrap_or(default_origin);
        let unknown = scope.root(Local::from_word(Word::TRUE));
        let lambda_list = fields.as_slice().get(5).copied().unwrap_or(unknown);
        return Ok((specializers, qualifier, qualifier_list, origin, lambda_list));
    }
    let qualifier = scope.root(Local::from_word(Word::NIL));
    let qualifier_list = scope.root(Local::from_word(Word::NIL));
    let origin = scope.root(Local::from_word(Word::NIL));
    let lambda_list = scope.root(Local::from_word(Word::TRUE));
    Ok((encoded, qualifier, qualifier_list, origin, lambda_list))
}

fn existing_or_intern<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    package: &str,
    name: &str,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    if let Some(package) = runtime.find_package(scope.context(), package)
        && let Some((symbol, _)) = Package::from_word(package).find_symbol_by_name(scope.context_mut(), name)?
    {
        return Ok(scope.root(Local::from_word(symbol)));
    }
    scope.intern(runtime, package, name)
}

fn intern_names<'ctx, const N: usize>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    names: [(&str, &str); N],
) -> Result<[ncl_object::Handle<'ctx>; N], ObjectError> {
    let mut symbols = [scope.root(Local::<Word>::from_word(Word::NIL)); N];
    for (symbol, (package, name)) in symbols.iter_mut().zip(names) {
        *symbol = scope.intern(runtime, package, name)?;
    }
    Ok(symbols)
}
