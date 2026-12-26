/// Slot of a method object holding the registry entry that defines it.
const METHOD_ENTRY_SLOT: usize = 0;

const fn method_protocol_type_error(ctx: &mut ThreadContext, datum: Word) -> ObjectError {
    typed_error(
        ctx,
        ncl_object::LispError::TypeError {
            datum,
            expected: ObjectType::Instance,
        },
    )
}

fn generic_name_argument<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let word = scope.get(function).as_word();
    if matches!(
        classify_object(scope.context(), word),
        ObjectRef::Function(_) | ObjectRef::Closure(_)
    ) && let Some(name) = generic_function_name(scope, runtime, function)?
        && has_method_registry(scope, runtime, name)?
    {
        return Ok(name);
    }
    Err(method_protocol_type_error(scope.context_mut(), word))
}

/// The registry entry of a method object.
fn method_entry<'ctx>(
    scope: &mut Scope<'ctx>,
    method: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let word = scope.get(method).as_word();
    if matches!(
        classify_object(scope.context(), word),
        ObjectRef::Instance(_)
    ) {
        let entry = slot_ref(scope.context(), Instance::from_word(word), METHOD_ENTRY_SLOT);
        if let Ok(entry) = entry
            && entry.is_cons()
        {
            return Ok(scope.root(Local::from_word(entry)));
        }
    }
    Err(method_protocol_type_error(scope.context_mut(), word))
}

/// The registry of `name` without the entries `keep` rejects.
fn retained_method_entries<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    mut keep: impl FnMut(
        &mut Scope<'ctx>,
        &ncl_object::HandleVec<'ctx>,
    ) -> Result<bool, ObjectError>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let registry = method_registry(scope, runtime, name)?;
    let entries = dispatch_list_to_handles(scope, registry)?;
    let mut retained = scope.root_many(&[]);
    for entry in entries.iter().copied() {
        let fields = dispatch_list_to_handles(scope, entry)?;
        if keep(scope, &fields)? {
            dispatch_push_handle(scope, &mut retained, entry);
        }
    }
    Ok(retained)
}

/// The first method of a generic function made without a lambda list gives it one.
fn adopt_method_lambda_list<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    entry: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let registry = method_registry(scope, runtime, name)?;
    let fields = dispatch_list_to_handles(scope, entry)?;
    let lambda_list = *fields.as_slice().get(6).ok_or(ObjectError::Layout)?;
    if scope.get(registry).as_word() != Word::NIL || scope.get(lambda_list).as_word() == Word::TRUE {
        return Ok(());
    }
    let parameters = dispatch_list_to_handles(scope, lambda_list)?;
    let generic = implicit_generic_lambda_list(scope, runtime, &parameters)?;
    let arity = required_parameter_count(scope.context(), scope.get(generic).as_word())?;
    set_generic_required_arity(scope, runtime, name, arity)?;
    set_generic_lambda_list(scope, runtime, name, generic)
}

/// Install `entry`, replacing the method that agrees on specializers and qualifiers.
fn install_method_entry<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    entry: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let new_fields = dispatch_list_to_handles(scope, entry)?;
    let [specializers, _, _, _, qualifier_list, ..] = new_fields.as_slice() else {
        return Err(ObjectError::Layout);
    };
    let (specializers, qualifier_list) = (*specializers, *qualifier_list);
    if let Some(arity) = generic_required_arity(scope, runtime, name)?
        && dispatch_list_to_handles(scope, specializers)?.len() != arity
    {
        return Err(defgeneric_program_error(scope));
    }
    if let Some(generic) = generic_lambda_list(scope, runtime, name)? {
        require_congruent(scope, runtime, generic, entry)?;
    } else {
        adopt_method_lambda_list(scope, runtime, name, entry)?;
    }
    let retained = retained_method_entries(scope, runtime, name, |scope, fields| {
        let [old_specializers, _, _, _, old_qualifier_list, ..] = fields.as_slice() else {
            return Err(ObjectError::Layout);
        };
        let old_specializers = scope.get(*old_specializers).as_word();
        let new_specializers = scope.get(specializers).as_word();
        let same_specializers = method_specializers_equal(
            scope.context_mut(),
            runtime,
            old_specializers,
            new_specializers,
        )?;
        let same_qualifiers = lisp_equal_word(
            scope.context(),
            scope.get(*old_qualifier_list).as_word(),
            scope.get(qualifier_list).as_word(),
            0,
        )?;
        Ok(!same_specializers || !same_qualifiers)
    })?;
    let mut entries = scope.root_many(&[]);
    dispatch_push_handle(scope, &mut entries, entry);
    for item in retained.iter().copied() {
        dispatch_push_handle(scope, &mut entries, item);
    }
    let registry = scope.make_list(runtime, &entries)?;
    set_method_registry(scope, runtime, name, registry)
}

/// Whether a generic function other than `name` holds `method`.
fn method_belongs_elsewhere<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    method: ncl_object::Handle<'ctx>,
) -> Result<bool, ObjectError> {
    let mapping = generic_function_mapping(scope, runtime)?;
    let generics = dispatch_list_to_handles(scope, mapping)?;
    for generic in generics.iter().copied() {
        let fields = dispatch_list_to_handles(scope, generic)?;
        let other = *fields.as_slice().get(1).ok_or(ObjectError::Layout)?;
        if scope.get(other).as_word() == scope.get(name).as_word() {
            continue;
        }
        let kept = retained_method_entries(scope, runtime, other, |scope, fields| {
            let held = *fields.as_slice().get(3).ok_or(ObjectError::Layout)?;
            Ok(scope.get(held).as_word() == scope.get(method).as_word())
        })?;
        if !kept.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn add_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let function = scope.root(Local::from_word(args.required(0)?));
    let method: ncl_object::Handle<'_> = scope.root(Local::from_word(args.required(1)?));
    let name = generic_name_argument(&mut scope, runtime, function)?;
    let entry = method_entry(&mut scope, method)?;
    let fields = dispatch_list_to_handles(&mut scope, entry)?;
    let specializers = *fields.as_slice().first().ok_or(ObjectError::Layout)?;
    let count = dispatch_list_to_handles(&mut scope, specializers)?.len();
    if generic_required_arity(&mut scope, runtime, name)?.is_some_and(|arity| arity != count)
        || method_belongs_elsewhere(&mut scope, runtime, name, method)?
    {
        return Err(ObjectError::TypeError);
    }
    install_method_entry(&mut scope, runtime, name, entry)?;
    Ok(scope.get(function).as_word())
}

fn remove_method_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let function = scope.root(Local::from_word(args.required(0)?));
    let method: ncl_object::Handle<'_> = scope.root(Local::from_word(args.required(1)?));
    let name = generic_name_argument(&mut scope, runtime, function)?;
    let retained = retained_method_entries(&mut scope, runtime, name, |scope, fields| {
        let held = *fields.as_slice().get(3).ok_or(ObjectError::Layout)?;
        Ok(scope.get(held).as_word() != scope.get(method).as_word())
    })?;
    let registry = scope.make_list(runtime, &retained)?;
    set_method_registry(&mut scope, runtime, name, registry)?;
    Ok(scope.get(function).as_word())
}

fn compute_applicable_methods_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let function = scope.root(Local::from_word(args.required(0)?));
    let argument_list: ncl_object::Handle<'_> = scope.root(Local::from_word(args.required(1)?));
    let name = generic_name_argument(&mut scope, runtime, function)?;
    let arguments = dispatch_list_to_handles(&mut scope, argument_list)?;
    let registry = method_registry(&mut scope, runtime, name)?;
    let entries = dispatch_list_to_handles(&mut scope, registry)?;
    let matches = lib_dispatch_selection::applicable_entries(
        &mut scope,
        runtime,
        name,
        &arguments,
        &entries,
    )?;
    let mut methods = scope.root_many(&[]);
    for entry in &matches {
        let method = *entry.fields.as_slice().get(3).ok_or(ObjectError::Layout)?;
        dispatch_push_handle(&mut scope, &mut methods, method);
    }
    let methods = scope.make_list(runtime, &methods)?;
    Ok(scope.get(methods).as_word())
}
