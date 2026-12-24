const KEY_ARGUMENTS: ncl_object::Parameter = ncl_object::Parameter {
    name: BuiltinName::new("ARGUMENTS"),
    ty: ncl_object::ParameterType::Any,
};

fn object_protocol_registrations() -> Vec<Registration> {
    [
        (
            "ALLOCATE-INSTANCE",
            allocate_instance_builtin as ncl_object::RustBuiltin,
        ),
        ("ENSURE-GENERIC-FUNCTION", ensure_generic_function_builtin),
        ("%STRUCTURE-LOAD-SLOT", structure_load_slot_builtin),
        (
            "MAKE-LOAD-FORM-SAVING-SLOTS",
            make_load_form_saving_slots_builtin,
        ),
    ]
    .into_iter()
    .map(|(name, callback)| Registration {
        identifier: BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name)),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(ARGS_1, KEY_ARGUMENTS),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            callback,
            |args| Ok(args.as_slice().to_vec()),
        ),
    })
    .collect()
}

/// The value of the keyword argument `name` in `arguments`, leftmost first.
fn keyword_argument(
    ctx: &ThreadContext,
    arguments: &[Word],
    name: &str,
) -> Result<Option<Word>, ObjectError> {
    let (pairs, remainder) = arguments.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(ObjectError::TypeError);
    }
    for &[key, value] in pairs {
        if symbol_name_string(ctx, key)? == name {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn allocate_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = args.required(0)?;
    if !is_class_metaobject(ctx, runtime, class)?
        || simple_vector_length(ctx, class)? <= CLASS_EFFECTIVE_SLOTS
        || simple_vector_ref(ctx, class, CLASS_KIND)? != Word::NIL
    {
        return Err(method_protocol_type_error(ctx, class));
    }
    let slot_count = class_effective_slots(ctx, class)?.len();
    let slots = vec![Word::UNBOUND; slot_count]; // check-added-lines: allow(unbound) instances start with unbound slots
    make_instance(ctx, runtime, class, &slots)
}

fn make_instances_obsolete_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    class_designator(ctx, runtime, designator)
}

fn ensure_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let options = args.as_slice().get(1..).unwrap_or(&[]);
    let lambda_list = keyword_argument(ctx, options, "LAMBDA-LIST")?;
    let mut scope = Scope::new(ctx);
    let written_name = scope.root(Local::from_word(args.required(0)?));
    let supplied_lambda_list =
        scope.root(Local::from_word(lambda_list.unwrap_or(Word::NIL)));
    let setf_generic = setf_generic_name(&mut scope, runtime, written_name)?;
    let name = setf_generic
        .as_ref()
        .map_or(written_name, |setf_name| setf_name.proxy);
    let name_word = scope.get(name).as_word();
    if !matches!(
        classify_object(scope.context(), name_word),
        ObjectRef::Symbol(_)
    ) || ncl_object::symbol_is_macro(scope.context(), name_word)?
    {
        return Err(defgeneric_program_error(&mut scope));
    }
    let function = symbol_function(scope.context(), name_word)?;
    if function.is_unbound() {
        let (_, _, ensure) = defgeneric_setup(&mut scope, runtime, name, supplied_lambda_list)?;
        let mut forms = scope.root_many(&[]);
        let progn = scope.intern(runtime, COMMON_LISP, "PROGN")?;
        macro_push_handle(&mut scope, &mut forms, progn);
        macro_push_handle(&mut scope, &mut forms, ensure);
        if setf_generic.is_some() {
            let alias = setf_generic_alias(&mut scope, runtime, written_name, name)?;
            macro_push_handle(&mut scope, &mut forms, alias);
        }
        let form = scope.make_list(runtime, &forms)?;
        evaluate(&mut scope, runtime, form, values)?;
        if lambda_list.is_none() {
            // The first method added determines the lambda list.
            let key = scope.intern(runtime, "NCL", GENERIC_REQUIRED_ARITY_KEY_NAME)?;
            let unknown = scope.root(Local::from_word(Word::NIL));
            set_symbol_plist_property(&mut scope, runtime, name, key, unknown)?;
            let any = scope.root(Local::from_word(Word::TRUE));
            set_generic_lambda_list(&mut scope, runtime, name, any)?;
        }
    } else {
        let function = scope.root(Local::from_word(function));
        generic_name_argument(&mut scope, runtime, function)?;
        if lambda_list.is_some() {
            let registry = method_registry(&mut scope, runtime, name)?;
            let entries = dispatch_list_to_handles(&mut scope, registry)?;
            for entry in entries.iter().copied() {
                require_congruent(&mut scope, runtime, supplied_lambda_list, entry)?;
            }
            let list = scope.get(supplied_lambda_list).as_word();
            let arity = required_parameter_count(scope.context(), list)?;
            set_generic_required_arity(&mut scope, runtime, name, arity)?;
            set_generic_lambda_list(&mut scope, runtime, name, supplied_lambda_list)?;
        }
    }
    values.clear();
    symbol_function(scope.context(), scope.get(name).as_word())
}

fn evaluate<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    form: ncl_object::Handle<'ctx>,
    values: &mut MultipleValues,
) -> Result<(), ObjectError> {
    let eval = scope.intern(runtime, COMMON_LISP, "EVAL")?;
    let eval = symbol_function(scope.context(), scope.get(eval).as_word())?;
    let eval = scope.root(Local::from_word(eval));
    let mut arguments = scope.root_many(&[]);
    macro_push_handle(scope, &mut arguments, form);
    scope.call_function(runtime, eval, &arguments, &mut BuiltinFunctionCaller, values)?;
    Ok(())
}

/// Returns the creation form and the initialization form of an instance.
fn make_load_form_saving_slots_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let object = args.required(0)?;
    let options = args.as_slice().get(1..).unwrap_or(&[]);
    let selected = keyword_argument(ctx, options, "SLOT-NAMES")?
        .map(|names| form_elements(ctx, names))
        .transpose()?;
    if let ObjectRef::Structure(_) = classify_object(ctx, object) {
        // Structure layouts carry no slot names to select by.
        if selected.is_some() {
            return Err(ObjectError::TypeError);
        }
        return structure_load_forms(ctx, runtime, object, values);
    }
    let instance = instance_arg(ctx, object)?;
    let class = instance_class(ctx, instance)?;
    let descriptors = class_effective_slots(ctx, class)?;
    let mut bound = Vec::new();
    for (index, descriptor) in descriptors.into_iter().enumerate() {
        // CLHS: without :SLOT-NAMES only the local slots are saved.
        if selected.is_none() && simple_vector_length(ctx, descriptor)? > 3 {
            continue;
        }
        let name = slot_key(ctx, descriptor)?;
        let value = initialization::read_slot(ctx, instance, index)?;
        if !value.is_unbound() && selected.as_ref().is_none_or(|names| names.contains(&name)) {
            bound.push((name, value));
        }
    }
    let class_name = class_name(ctx, class)?;

    let mut scope = Scope::new(ctx);
    let object: ncl_object::Handle<'_> = scope.root(Local::from_word(object));
    let class_name: ncl_object::Handle<'_> = scope.root(Local::from_word(class_name));
    let pairs = bound
        .into_iter()
        .map(|(name, value)| {
            (
                scope.root(Local::from_word(name)),
                scope.root(Local::from_word(value)),
            )
        })
        .collect::<Vec<(ncl_object::Handle<'_>, ncl_object::Handle<'_>)>>();
    let [progn, setf, slot_value, allocate, find_class] = intern_names(
        &mut scope,
        runtime,
        [
            (COMMON_LISP, "PROGN"),
            (COMMON_LISP, "SETF"),
            (COMMON_LISP, "SLOT-VALUE"),
            (COMMON_LISP, "ALLOCATE-INSTANCE"),
            (COMMON_LISP, "FIND-CLASS"),
        ],
    )?;
    let quoted_class_name = quoted(&mut scope, runtime, class_name)?;
    let found = make_form(&mut scope, runtime, &[find_class, quoted_class_name])?;
    let creation = make_form(&mut scope, runtime, &[allocate, found])?;
    let quoted_object = quoted(&mut scope, runtime, object)?;
    let mut forms = scope.root_many(&[]);
    macro_push_handle(&mut scope, &mut forms, progn);
    for (name, value) in pairs {
        let quoted_name = quoted(&mut scope, runtime, name)?;
        let quoted_value = quoted(&mut scope, runtime, value)?;
        let place = make_form(&mut scope, runtime, &[slot_value, quoted_object, quoted_name])?;
        let assignment = make_form(&mut scope, runtime, &[setf, place, quoted_value])?;
        macro_push_handle(&mut scope, &mut forms, assignment);
    }
    let initialization = scope.make_list(runtime, &forms)?;
    let creation = scope.get(creation).as_word();
    values.set(&[creation, scope.get(initialization).as_word()]);
    Ok(creation)
}

/// The load forms of a structure: an empty one of the same layout, then one
/// assignment for each slot.
fn structure_load_forms(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let layout = ncl_object::structure_layout(ctx, object)?;
    let count = runtime
        .structure_layout_size(layout)
        .ok_or(ObjectError::Layout)?;
    let slots = (0..count)
        .map(|index| ncl_object::structure_ref(ctx, object, index))
        .collect::<Result<Vec<_>, _>>()?;

    let mut scope = Scope::new(ctx);
    let object: ncl_object::Handle<'_> = scope.root(Local::from_word(object));
    let slots = slots
        .into_iter()
        .map(|value| scope.root(Local::from_word(value)))
        .collect::<Vec<ncl_object::Handle<'_>>>();
    let [progn, make, set] = intern_names(
        &mut scope,
        runtime,
        [
            (COMMON_LISP, "PROGN"),
            (COMMON_LISP, "%STRUCTURE-MAKE"),
            (COMMON_LISP, "%STRUCTURE-LOAD-SLOT"),
        ],
    )?;
    let fixnum = |value: usize| {
        i64::try_from(value)
            .map(Word::fixnum)
            .map_err(|_| ObjectError::Layout)
    };
    let id = usize::try_from(u32::from(layout)).map_err(|_| ObjectError::Layout)?;
    let id = scope.root(Local::from_word(fixnum(id)?));
    let nil = scope.root(Local::from_word(Word::NIL));
    let empty = std::iter::once(make)
        .chain(std::iter::once(id))
        .chain(std::iter::repeat_n(nil, count))
        .collect::<Vec<_>>();
    let creation = make_form(&mut scope, runtime, &empty)?;
    let quoted_object = quoted(&mut scope, runtime, object)?;
    let mut forms = scope.root_many(&[]);
    macro_push_handle(&mut scope, &mut forms, progn);
    for (index, value) in slots.into_iter().enumerate() {
        let index = scope.root(Local::from_word(fixnum(index)?));
        let quoted_value = quoted(&mut scope, runtime, value)?;
        let assignment =
            make_form(&mut scope, runtime, &[set, quoted_object, index, quoted_value])?;
        macro_push_handle(&mut scope, &mut forms, assignment);
    }
    let initialization = scope.make_list(runtime, &forms)?;
    let creation = scope.get(creation).as_word();
    values.set(&[creation, scope.get(initialization).as_word()]);
    Ok(creation)
}

/// Stores the value of one slot when a structure load form is evaluated.
fn structure_load_slot_builtin(
    ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let index = Fixnum::try_from_word(args.required(1)?).map_err(|_| ObjectError::TypeError)?;
    let index = usize::try_from(index.value()).map_err(|_| ObjectError::TypeError)?;
    let value = args.required(2)?;
    ncl_object::structure_set(ctx, args.required(0)?, index, value)?;
    Ok(value)
}
