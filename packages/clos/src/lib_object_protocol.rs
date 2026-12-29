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
            if name == "ALLOCATE-INSTANCE" { allocate_instance_generic } else { callback },
            |args| Ok(args.as_slice().to_vec()),
        ),
    })
    .chain(std::iter::once(Registration {
        identifier: BuiltinIdentifier::new(BuiltinPackage::NclMop, BuiltinName::new("%ALLOCATE-INSTANCE-DEFAULT")),
        implementation: BuiltinImplementation::adapted(
            Builtin {
                lambda_list: LambdaList::with_rest(ARGS_1, KEY_ARGUMENTS),
                convention: ncl_object::BuiltinConvention::Adapted,
            },
            allocate_instance_builtin,
            |args| Ok(args.as_slice().to_vec()),
        ),
    }))
    .collect()
}

fn allocate_instance_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let class = scope.root(Local::from_word(args.required(0)?));
    let generation_cell = class_generation_cell(&mut scope, runtime)?;
    let class_word = scope.get(class).as_word();
    let generation = car(scope.context(), scope.get(generation_cell).as_word())?;
    if !allocatable_classes(scope.context(), runtime, generation)?.contains(&class_word) {
        // Read before the checks, so that a change in between has a new generation.
        let generation = scope.root(Local::from_word(generation));
        let ctx = scope.context_mut();
        if !is_class_metaobject(ctx, runtime, class_word)?
            || is_condition_descriptor(ctx, class_word)?
        {
            return Err(method_protocol_type_error(ctx, class_word));
        }
        if simple_vector_ref(ctx, class_word, CLASS_KIND)? != Word::NIL {
            return allocate_structure(ctx, runtime, class_word);
        }
        if !mop::class_is_finalized(ctx, class_word)? {
            return Err(method_protocol_type_error(ctx, class_word));
        }
        remember_allocatable(&mut scope, runtime, class, generation)?;
    }
    let class_word = scope.get(class).as_word();
    let slots = simple_vector_ref(scope.context(), class_word, CLASS_EFFECTIVE_SLOTS)?;
    let slot_count = match slots {
        Word::NIL => 0,
        slots => simple_vector_length(scope.context(), slots)?,
    };
    let slots = vec![Word::UNBOUND; slot_count]; // check-added-lines: allow(unbound) instances start with unbound slots
    make_instance(scope.context_mut(), runtime, class_word, &slots)
}

/// The library word with the classes that ALLOCATE-INSTANCE accepted: a simple
/// vector of a class generation and the finalized standard classes in it.
const ALLOCATABLE_CLASSES: &str = "%CLOS-ALLOCATABLE-CLASSES";
/// A full list starts again, which bounds its search.
const ALLOCATABLE_LIMIT: usize = 64;

/// Checks whether MAKE-INSTANCE accepts a class, reusing a finalized standard class.
///
/// # Errors
/// Returns an object error for malformed descriptors or failed allocations.
pub fn class_is_instantiable_cached<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: Handle<'ctx, Word>,
) -> Result<bool, ObjectError> {
    const CACHE: &str = "%CLOS-INSTANTIABLE-CLASS";
    let cell = class_generation_cell(scope, runtime)?;
    let generation = car(scope.context(), scope.get(cell).as_word())?;
    let generation = scope.root::<Word>(Local::from_word(generation));
    let class_word = scope.get(class).as_word();
    if let Some(cache) = runtime.library_word(CACHE) {
        let fields = simple_vector_words(scope.context(), cache)?;
        if *fields.first().ok_or(ObjectError::TypeError)? == scope.get(generation).as_word()
            && *fields.get(1).ok_or(ObjectError::TypeError)? == class_word
            && *fields.get(2).ok_or(ObjectError::TypeError)?
                == simple_vector_ref(scope.context(), class_word, CLASS_IDENTITY)?
            && simple_vector_ref(scope.context(), class_word, CLASS_KIND)? == Word::NIL
        {
            return Ok(true);
        }
    }
    let result = mop::class_is_instantiable(scope.context(), class_word)?;
    if result
        && simple_vector_length(scope.context(), class_word)? > CLASS_IDENTITY
        && simple_vector_ref(scope.context(), class_word, CLASS_KIND)? == Word::NIL
        && has_class_identity(scope.context_mut(), runtime, class_word)?
    {
        let class_word = scope.get(class).as_word();
        let identity = simple_vector_ref(scope.context(), class_word, CLASS_IDENTITY)?;
        let generation = scope.get(generation).as_word();
        let words = root_words(scope, &[generation, class_word, identity]);
        if let Ok(cache) = scope.make_simple_vector(runtime, &words) {
            runtime.register_library_word(CACHE, scope.get(cache).as_word());
        }
    }
    Ok(result)
}

/// The classes that ALLOCATE-INSTANCE accepted in this class `generation`.
fn allocatable_classes(
    ctx: &ThreadContext,
    runtime: &Runtime,
    generation: Word,
) -> Result<Vec<Word>, ObjectError> {
    let Some(accepted) = runtime.library_word(ALLOCATABLE_CLASSES) else {
        return Ok(Vec::new());
    };
    let mut classes = simple_vector_words(ctx, accepted)?;
    if classes.first() != Some(&generation) {
        return Ok(Vec::new());
    }
    Ok(classes.split_off(1))
}

/// Adds `class` to the `allocatable_classes` of `generation`.
fn remember_allocatable<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class: ncl_object::Handle<'ctx>,
    generation: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let [class, generation] = [class, generation].map(|handle| scope.get(handle).as_word());
    let mut known = allocatable_classes(scope.context(), runtime, generation)?;
    if known.len() >= ALLOCATABLE_LIMIT {
        known.clear();
    }
    let words = [generation, class].into_iter().chain(known);
    let words = root_words(scope, &words.collect::<Vec<_>>());
    let accepted = scope.make_simple_vector(runtime, &words)?;
    runtime.register_library_word(ALLOCATABLE_CLASSES, scope.get(accepted).as_word());
    Ok(())
}

/// CLHS ALLOCATE-INSTANCE: a new structure, whose slots hold NIL, when `class`
/// is the class of a structure layout.
fn allocate_structure(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
) -> Result<Word, ObjectError> {
    let name = simple_vector_ref(ctx, class, CLASS_NAME)?;
    if matches!(classify_object(ctx, name), ObjectRef::Symbol(_))
        && let Some(layout) = runtime.structure_layout_for_symbol(ctx, name)
        && runtime.structure_class(ctx, layout) == Some(class)
    {
        let count = runtime
            .structure_layout_size(layout)
            .ok_or(ObjectError::Layout)?;
        return ncl_object::make_structure(ctx, runtime, layout, &vec![Word::NIL; count]);
    }
    Err(method_protocol_type_error(ctx, class))
}

fn make_instances_obsolete_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let designator = args.required(0)?;
    let named = matches!(classify_object(ctx, designator), ObjectRef::Symbol(_));
    let class = class_designator(ctx, runtime, designator)?;
    if named {
        let mut scope = Scope::new(ctx);
        let arguments = root_words(&mut scope, &[class]);
        let name = scope.intern(runtime, COMMON_LISP, "MAKE-INSTANCES-OBSOLETE")?;
        let function = symbol_function(scope.context(), scope.get(name).as_word())?;
        let function = scope.root(Local::from_word(function));
        let result = scope.call_function(runtime, function, &arguments, &mut BuiltinFunctionCaller, values)?;
        return Ok(scope.get(result).as_word());
    }
    Ok(class)
}

fn ensure_generic_function_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let written_name = scope.root(Local::from_word(args.required(0)?));
    let options = rest_argument_handles(&mut scope, args);
    let [lambda_list, precedence, ..] = keyword_arguments(
        &mut scope,
        runtime,
        options.as_slice(),
        [
            "LAMBDA-LIST",
            "ARGUMENT-PRECEDENCE-ORDER",
            "DECLARE",
            "DOCUMENTATION",
            "ENVIRONMENT",
            "GENERIC-FUNCTION-CLASS",
            "METHOD-CLASS",
            "METHOD-COMBINATION",
        ],
    )?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let supplied_lambda_list = lambda_list.unwrap_or(nil);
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
            set_argument_precedence(&mut scope, runtime, name, &[])?;
        }
    }
    if let Some(precedence) = precedence {
        apply_argument_precedence(&mut scope, runtime, name, precedence)?;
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
    scope.call_function(
        runtime,
        eval,
        &arguments,
        &mut BuiltinFunctionCaller,
        values,
    )?;
    Ok(())
}

/// Returns the creation form and the initialization form of an instance.
fn make_load_form_saving_slots_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let object = scope.root::<Word>(Local::from_word(args.required(0)?));
    let options = rest_argument_handles(&mut scope, args);
    let [selected, _environment] = keyword_arguments(
        &mut scope,
        runtime,
        options.as_slice(),
        ["SLOT-NAMES", "ENVIRONMENT"],
    )?;
    let selected = selected
        .map(|names| form_elements(scope.context(), scope.get(names).as_word()))
        .transpose()?;
    let object = scope.get(object).as_word();
    drop(scope);
    if let ObjectRef::Structure(_) = classify_object(ctx, object) {
        return structure_load_forms(ctx, runtime, object, selected.as_deref(), values);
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
        let place = make_form(
            &mut scope,
            runtime,
            &[slot_value, quoted_object, quoted_name],
        )?;
        let assignment = make_form(&mut scope, runtime, &[setf, place, quoted_value])?;
        macro_push_handle(&mut scope, &mut forms, assignment);
    }
    let initialization = scope.make_list(runtime, &forms)?;
    let creation = scope.get(creation).as_word();
    values.set(&[creation, scope.get(initialization).as_word()]);
    Ok(creation)
}

/// The names of the cells of a structure of `layout`, in cell order.
fn structure_slot_names(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    layout: ncl_object::StructureLayout,
) -> Result<Vec<Word>, ObjectError> {
    let class = runtime
        .structure_class(ctx, layout)
        .ok_or(ObjectError::Layout)?;
    class_effective_slots(ctx, class)?
        .into_iter()
        .map(|slot| slot_key(ctx, slot))
        .collect()
}

/// The load forms of a structure: an empty one of the same layout, then one
/// assignment for each slot, or for each `selected` one.
fn structure_load_forms(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
    selected: Option<&[Word]>,
    values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let layout = ncl_object::structure_layout(ctx, object)?;
    let count = runtime
        .structure_layout_size(layout)
        .ok_or(ObjectError::Layout)?;
    let saved = match selected {
        None => vec![true; count],
        Some(selected) => structure_slot_names(ctx, runtime, layout)?
            .iter()
            .map(|name| selected.contains(name))
            .collect(),
    };
    let slots = (0..count)
        .zip(saved)
        .filter(|(_, saved)| *saved)
        .map(|(index, _)| Ok((index, ncl_object::structure_ref(ctx, object, index)?)))
        .collect::<Result<Vec<_>, ObjectError>>()?;

    let mut scope = Scope::new(ctx);
    let object: ncl_object::Handle<'_> = scope.root(Local::from_word(object));
    let slots = slots
        .into_iter()
        .map(|(index, value)| (index, scope.root(Local::from_word(value))))
        .collect::<Vec<(usize, ncl_object::Handle<'_>)>>();
    let [progn, make, set] = intern_names(
        &mut scope,
        runtime,
        [
            (COMMON_LISP, "PROGN"),
            (COMMON_LISP, "%STRUCTURE-MAKE"),
            (COMMON_LISP, "%STRUCTURE-SET"),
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
    for (index, value) in slots {
        let index = scope.root(Local::from_word(fixnum(index)?));
        let quoted_value = quoted(&mut scope, runtime, value)?;
        let assignment = make_form(
            &mut scope,
            runtime,
            &[set, quoted_object, index, quoted_value, id],
        )?;
        macro_push_handle(&mut scope, &mut forms, assignment);
    }
    let initialization = scope.make_list(runtime, &forms)?;
    let creation = scope.get(creation).as_word();
    values.set(&[creation, scope.get(initialization).as_word()]);
    Ok(creation)
}
