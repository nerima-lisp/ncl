struct SlotSpec<'ctx> {
    name: ncl_object::Handle<'ctx>,
    initargs: Vec<ncl_object::Handle<'ctx>>,
    initform: Option<ncl_object::Handle<'ctx>>,
    readers: Vec<ncl_object::Handle<'ctx>>,
    writers: Vec<ncl_object::Handle<'ctx>>,
    accessors: Vec<ncl_object::Handle<'ctx>>,
    shared: bool,
}

/// Parse one slot specifier. `None` marks a specifier CLHS rejects with a
/// `program-error`.
fn defclass_slot<'ctx>(
    scope: &mut Scope<'ctx>,
    slot_form: ncl_object::Handle<'ctx>,
) -> Result<Option<SlotSpec<'ctx>>, ObjectError> {
    let word = scope.get(slot_form).as_word();
    let fields = if matches!(classify_object(scope.context(), word), ObjectRef::Symbol(_)) {
        scope.root_many(&[Local::from_word(word)])
    } else {
        macro_list_to_handles(scope, slot_form)?
    };
    let Some(name) = fields.as_slice().first().copied() else {
        return Ok(None);
    };
    let name_word = scope.get(name).as_word();
    if !matches!(
        classify_object(scope.context(), name_word),
        ObjectRef::Symbol(_)
    ) || fields.len() % 2 == 0
    {
        return Ok(None);
    }
    let mut slot = SlotSpec {
        name,
        initargs: Vec::new(),
        initform: None,
        readers: Vec::new(),
        writers: Vec::new(),
        accessors: Vec::new(),
        shared: false,
    };
    let mut single_options = Vec::new();
    let options = fields.iter().copied().skip(1).collect::<Vec<_>>();
    for pair in options.as_chunks::<2>().0 {
        let [key, value] = *pair;
        let key_word = scope.get(key).as_word();
        if !matches!(
            classify_object(scope.context(), key_word),
            ObjectRef::Symbol(_)
        ) {
            return Ok(None);
        }
        let key_name = symbol_name_string(scope.context(), key_word)?;
        let value_is_nil = scope.get(value).as_word() == Word::NIL;
        match key_name.trim_start_matches(':') {
            "INITARG" => slot.initargs.push(value),
            "READER" if !value_is_nil => slot.readers.push(value),
            "WRITER" if !value_is_nil => slot.writers.push(value),
            "ACCESSOR" if !value_is_nil => slot.accessors.push(value),
            option @ ("INITFORM" | "TYPE" | "DOCUMENTATION" | "ALLOCATION") => {
                if single_options.contains(&option.to_owned()) {
                    return Ok(None);
                }
                single_options.push(option.to_owned());
                if option == "INITFORM" {
                    slot.initform = Some(value);
                }
                if option == "ALLOCATION" {
                    let allocation = scope.get(value).as_word();
                    slot.shared = matches!(
                        classify_object(scope.context(), allocation),
                        ObjectRef::Symbol(_)
                    ) && symbol_name_string(scope.context(), allocation)? == "CLASS";
                }
            }
            _ => return Ok(None), // check-added-lines: allow(wildcard) unknown slot options are errors
        }
    }
    Ok(Some(slot))
}

/// Whether the class options are the standard ones, each given once, with
/// distinct `:default-initargs` keys.
fn defclass_options_are_valid<'ctx>(
    scope: &mut Scope<'ctx>,
    options: &[ncl_object::Handle<'ctx>],
) -> Result<bool, ObjectError> {
    let mut seen = Vec::new();
    for option in options.iter().copied() {
        if !scope.get(option).as_word().is_cons() {
            return Ok(false);
        }
        let fields = macro_list_to_handles(scope, option)?;
        let Some(key) = fields.as_slice().first().copied() else {
            return Ok(false);
        };
        let key_word = scope.get(key).as_word();
        if !matches!(
            classify_object(scope.context(), key_word),
            ObjectRef::Symbol(_)
        ) {
            return Ok(false);
        }
        let key_name = symbol_name_string(scope.context(), key_word)?;
        let key_name = key_name.trim_start_matches(':').to_owned();
        if !["DEFAULT-INITARGS", "DOCUMENTATION", "METACLASS"].contains(&key_name.as_str())
            || seen.contains(&key_name)
        {
            return Ok(false);
        }
        if key_name == "DEFAULT-INITARGS" {
            if fields.len() % 2 == 0 {
                return Ok(false);
            }
            let mut initargs = Vec::new();
            for initarg in fields.iter().copied().skip(1).step_by(2) {
                let word = scope.get(initarg).as_word();
                if initargs.contains(&word) {
                    return Ok(false);
                }
                initargs.push(word);
            }
        }
        seen.push(key_name);
    }
    Ok(true)
}

fn defclass_slots<'ctx>(
    scope: &mut Scope<'ctx>,
    slot_forms: &[ncl_object::Handle<'ctx>],
) -> Result<Option<Vec<SlotSpec<'ctx>>>, ObjectError> {
    let mut slots: Vec<SlotSpec<'ctx>> = Vec::new();
    for slot_form in slot_forms.iter().copied() {
        let Some(slot) = defclass_slot(scope, slot_form)? else {
            return Ok(None);
        };
        let name = scope.get(slot.name).as_word();
        if slots.iter().any(|other| scope.get(other.name).as_word() == name) {
            return Ok(None);
        }
        slots.push(slot);
    }
    Ok(Some(slots))
}

fn defclass_superclass<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    supers: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    reject_built_in_classes(scope, runtime, supers)?;
    let mut direct_superclasses = scope.root_many(&[]);
    for superclass in supers.iter().copied() {
        let class = superclass_named(scope, runtime, superclass)?;
        macro_push_handle(scope, &mut direct_superclasses, class);
    }
    if direct_superclasses.len() > 1 {
        return scope.make_list(runtime, &direct_superclasses);
    }
    if let Some(parent) = direct_superclasses.as_slice().first().copied() {
        let parent = scope.get(parent).as_word();
        return Ok(scope.root(Local::from_word(parent)));
    }
    let standard_object = scope.intern(runtime, COMMON_LISP, "STANDARD-OBJECT")?;
    let standard_object = scope.get(standard_object).as_word();
    let class = class_designator(scope.context_mut(), runtime, standard_object)?;
    Ok(scope.root(Local::from_word(class)))
}

/// Create the class, or redefine the one that the name has.
fn defclass_register<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    superclass: ncl_object::Handle<'ctx>,
    slots: &[SlotSpec<'ctx>],
) -> Result<(), ObjectError> {
    let registered = register_class_definition(scope, runtime, name, superclass, slots);
    // A failed redefinition may have changed some of the classes.
    advance_class_generation(scope, runtime)?;
    registered
}

fn register_class_definition<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    superclass: ncl_object::Handle<'ctx>,
    slots: &[SlotSpec<'ctx>],
) -> Result<(), ObjectError> {
    let mut descriptors = scope.root_many(&[]);
    let nil: ncl_object::Handle<'_> = scope.root(Local::from_word(Word::NIL));
    for slot in slots {
        // One initarg is stored as itself, several as a list, and so is a lone
        // NIL, which names an argument too.
        let initarg = match slot.initargs.as_slice() {
            [] => nil,
            [only] if scope.get(*only).as_word() != Word::NIL => *only,
            several => make_form(scope, runtime, several)?,
        };
        // check-added-lines: allow(unbound) replaced by %CLOS-SET-INITFUNCTION
        let initfunction = scope.root(Local::from_word(Word::UNBOUND));
        let mut fields = scope.root_many(&[]);
        // check-added-lines: allow(index) Array literal, not indexing.
        for field in [slot.name, initarg, initfunction] {
            macro_push_handle(scope, &mut fields, field);
        }
        if slot.shared {
            // The value of a class-allocated slot lives in one cell of the descriptor.
            // check-added-lines: allow(unbound) a new shared slot is unbound
            let value = scope.root(Local::from_word(Word::UNBOUND));
            let cell = scope.make_cons(runtime, value, nil)?;
            macro_push_handle(scope, &mut fields, cell);
        }
        let descriptor = scope.make_simple_vector(runtime, &fields)?;
        macro_push_handle(scope, &mut descriptors, descriptor);
    }
    let slots = scope.make_simple_vector(runtime, &descriptors)?;
    let definition = [name, superclass, slots].map(|handle| scope.get(handle).as_word());
    let [name_word, superclass_word, slots_word] = definition;
    if redefine_class(
        scope.context_mut(),
        runtime,
        name_word,
        superclass_word,
        slots_word,
    )? {
        return Ok(());
    }
    let class_name = symbol_name_string(scope.context(), scope.get(name).as_word())?;
    let name_word = scope.get(name).as_word();
    let superclass_word = scope.get(superclass).as_word();
    let slots_word = scope.get(slots).as_word();
    let class = make_class(
        scope.context_mut(),
        runtime,
        name_word,
        superclass_word,
        slots_word,
        Word::NIL,
    )?;
    let class: ncl_object::Handle<'_> = scope.root(Local::from_word(class));
    let class_word = scope.get(class).as_word();
    runtime.define_class(scope.context_mut(), class_name, class_word)
}

/// `(defmethod function (parameter... (instance class)) body)`.
fn defclass_method<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    function: ncl_object::Handle<'ctx>,
    class_name: ncl_object::Handle<'ctx>,
    leading_parameter: Option<ncl_object::Handle<'ctx>>,
    body: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let defmethod = scope.intern(runtime, COMMON_LISP, "DEFMETHOD")?;
    let instance = scope.intern(runtime, "NCL", "INSTANCE")?;
    let specialized = make_form(scope, runtime, &[instance, class_name])?;
    let lambda_list = match leading_parameter {
        Some(parameter) => make_form(scope, runtime, &[parameter, specialized])?,
        None => make_form(scope, runtime, &[specialized])?,
    };
    make_form(scope, runtime, &[defmethod, function, lambda_list, body])
}

/// `(%CLOS-DEFINE-CLASS 'name '(superclass...) '(slot...))`.
fn define_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let name = scope.root(Local::from_word(args.required(0)?));
    let supers = scope.root(Local::from_word(args.required(1)?));
    let slots = scope.root(Local::from_word(args.required(2)?));
    let supers = macro_list_to_handles(&mut scope, supers)?;
    let slots = macro_list_to_handles(&mut scope, slots)?;
    let slots =
        defclass_slots(&mut scope, slots.as_slice())?.ok_or(ObjectError::TypeError)?;
    reject_built_in_classes(&mut scope, runtime, &[name])?;
    let superclass = defclass_superclass(&mut scope, runtime, supers.as_slice())?;
    defclass_register(&mut scope, runtime, name, superclass, &slots)?;
    Ok(Word::NIL)
}

/// Build the forms that run when the DEFCLASS form is evaluated: the class
/// `definition`, initfunction installation, accessor methods, and the class as
/// the value.
fn defclass_expansion<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    class_name: ncl_object::Handle<'ctx>,
    definition: ncl_object::Handle<'ctx>,
    slots: &[SlotSpec<'ctx>],
    options: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [progn, set_initfunction, function, lambda, slot_value, slot_value_set, setf, find_class] =
        intern_names(
            scope,
            runtime,
            [
                (COMMON_LISP, "PROGN"),
                (COMMON_LISP, "%CLOS-SET-INITFUNCTION"),
                (COMMON_LISP, "FUNCTION"),
                (COMMON_LISP, "LAMBDA"),
                (COMMON_LISP, "SLOT-VALUE"),
                (COMMON_LISP, "SLOT-VALUE-SET"),
                (COMMON_LISP, "SETF"),
                (COMMON_LISP, "FIND-CLASS"),
            ],
        )?;
    let instance = scope.intern(runtime, "NCL", "INSTANCE")?;
    let new_value = scope.intern(runtime, "NCL", "NEW-VALUE")?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let quoted_class = quoted(scope, runtime, class_name)?;
    let mut forms = scope.root_many(&[]);
    macro_push_handle(scope, &mut forms, progn);
    macro_push_handle(scope, &mut forms, definition);
    for slot in slots {
        let quoted_slot = quoted(scope, runtime, slot.name)?;
        if let Some(initform) = slot.initform {
            let thunk = make_form(scope, runtime, &[lambda, nil, initform])?;
            let thunk = make_form(scope, runtime, &[function, thunk])?;
            let install = make_form(
                scope,
                runtime,
                &[set_initfunction, quoted_class, quoted_slot, thunk],
            )?;
            macro_push_handle(scope, &mut forms, install);
        }
        let read = make_form(scope, runtime, &[slot_value, instance, quoted_slot])?;
        let write = make_form(
            scope,
            runtime,
            &[slot_value_set, instance, quoted_slot, new_value],
        )?;
        for reader in slot.readers.iter().chain(&slot.accessors).copied() {
            let method = defclass_method(scope, runtime, reader, class_name, None, read)?;
            macro_push_handle(scope, &mut forms, method);
        }
        let mut writers = slot.writers.clone();
        for accessor in slot.accessors.iter().copied() {
            writers.push(make_form(scope, runtime, &[setf, accessor])?);
        }
        for writer in writers {
            let method =
                defclass_method(scope, runtime, writer, class_name, Some(new_value), write)?;
            macro_push_handle(scope, &mut forms, method);
        }
    }
    let install = default_initargs_form(scope, runtime, quoted_class, options)?;
    macro_push_handle(scope, &mut forms, install);
    let class = make_form(scope, runtime, &[find_class, quoted_class])?;
    macro_push_handle(scope, &mut forms, class);
    scope.make_list(runtime, &forms)
}

/// `(%CLOS-SET-DEFAULT-INITARGS 'class (list (cons 'key #'(lambda () form))...))`.
fn default_initargs_form<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    quoted_class: ncl_object::Handle<'ctx>,
    options: &[ncl_object::Handle<'ctx>],
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let [set, list, cons, function, lambda] = intern_names(
        scope,
        runtime,
        [
            (COMMON_LISP, "%CLOS-SET-DEFAULT-INITARGS"),
            (COMMON_LISP, "LIST"),
            (COMMON_LISP, "CONS"),
            (COMMON_LISP, "FUNCTION"),
            (COMMON_LISP, "LAMBDA"),
        ],
    )?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let mut entries = scope.root_many(&[]);
    macro_push_handle(scope, &mut entries, list);
    for option in options.iter().copied() {
        let fields = macro_list_to_handles(scope, option)?;
        let Some(key) = fields.as_slice().first().copied() else {
            continue;
        };
        let key_word = scope.get(key).as_word();
        if symbol_name_string(scope.context(), key_word)?.trim_start_matches(':')
            != "DEFAULT-INITARGS"
        {
            continue;
        }
        let pairs = fields.iter().copied().skip(1).collect::<Vec<_>>();
        for &[initarg, form] in pairs.as_chunks::<2>().0 {
            let initarg = quoted(scope, runtime, initarg)?;
            let thunk = make_form(scope, runtime, &[lambda, nil, form])?;
            let thunk = make_form(scope, runtime, &[function, thunk])?;
            let entry = make_form(scope, runtime, &[cons, initarg, thunk])?;
            macro_push_handle(scope, &mut entries, entry);
        }
    }
    let entries = scope.make_list(runtime, &entries)?;
    make_form(scope, runtime, &[set, quoted_class, entries])
}

fn set_default_initargs_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = class_designator(ctx, runtime, args.required(0)?)?;
    ncl_object::simple_vector_set(ctx, class, CLASS_DEFAULT_INITARGS, args.required(1)?)?;
    Ok(Word::NIL)
}

fn defclass_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = Scope::new(ctx);
    let form = scope.root(Local::from_word(args.required(0)?));
    let parts = macro_list_to_handles(&mut scope, form)?;
    let name = *parts.as_slice().get(1).ok_or(ObjectError::TypeError)?;
    let name_word = scope.get(name).as_word();
    ncl_types::declaration_names::check_type_name(scope.context_mut(), runtime, name_word)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let supers_form = parts.as_slice().get(2).copied().unwrap_or(nil);
    let slots_form = parts.as_slice().get(3).copied().unwrap_or(nil);
    let supers = macro_list_to_handles(&mut scope, supers_form)?;
    let slot_forms = macro_list_to_handles(&mut scope, slots_form)?;
    let options = parts.iter().copied().skip(4).collect::<Vec<_>>();
    let Some(slots) = defclass_slots(&mut scope, slot_forms.as_slice())? else {
        return definition_error_expansion(&mut scope, runtime, name);
    };
    if !defclass_options_are_valid(&mut scope, &options)? {
        return definition_error_expansion(&mut scope, runtime, name);
    }
    // CLHS DEFCLASS: later forms of the same file can name the class. One that
    // exists already is redefined only when the form is evaluated, and one with
    // an undefined superclass is defined only then.
    let name_word = scope.get(name).as_word();
    if lookup_class_designator(scope.context_mut(), runtime, name_word)?.is_none()
        && superclasses_are_defined(&mut scope, runtime, supers.as_slice())?
    {
        let superclass = defclass_superclass(&mut scope, runtime, supers.as_slice())?;
        defclass_register(&mut scope, runtime, name, superclass, &slots)?;
    }
    let define_class = scope.intern(runtime, COMMON_LISP, "%CLOS-DEFINE-CLASS")?;
    let quoted_name = quoted(&mut scope, runtime, name)?;
    let quoted_supers = quoted(&mut scope, runtime, supers_form)?;
    let quoted_slots = quoted(&mut scope, runtime, slots_form)?;
    let definition = make_form(
        &mut scope,
        runtime,
        &[define_class, quoted_name, quoted_supers, quoted_slots],
    )?;
    let expansion = defclass_expansion(&mut scope, runtime, name, definition, &slots, &options)?;
    Ok(scope.get(expansion).as_word())
}
