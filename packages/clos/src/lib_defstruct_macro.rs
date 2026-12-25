#[expect(
    clippy::too_many_lines,
    reason = "The DEFSTRUCT expansion validates options and emits related accessors and constructors together."
)]
fn defstruct_macro_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let mut scope = ncl_object::Scope::new(ctx);
    let form = scope.root(ncl_object::Local::from_word(args.required(0)?));
    let parts = macro_list_to_handles(&mut scope, form)?;
    let name_form = *parts.as_slice().get(1).ok_or(ObjectError::TypeError)?;
    let header = if scope.get(name_form).as_word().is_cons() {
        macro_list_to_handles(&mut scope, name_form)?
    } else {
        let name_word = scope.get(name_form).as_word();
        scope.root_many(&[ncl_object::Local::from_word(name_word)])
    };
    let name = *header.as_slice().first().ok_or(ObjectError::TypeError)?;
    let name_text = symbol_name_string(scope.context(), scope.get(name).as_word())?;
    let name_word = scope.get(name).as_word();
    ncl_types::declaration_names::check_type_name(scope.context_mut(), runtime, name_word)?;
    let definition_package = {
        let package = defstruct_package(&mut scope, runtime, name)?;
        let package_name = ncl_object::Package::from_word(package).name(scope.context())?;
        let length = ncl_object::string_length(scope.context(), package_name)?;
        (0..length)
            .map(|index| ncl_object::string_ref(scope.context(), package_name, index))
            .collect::<Result<String, _>>()?
    };
    let mut options = DefstructOptions::new(&name_text);
    for option in header.as_slice().iter().copied().skip(1) {
        let fields = if scope.get(option).as_word().is_cons() {
            macro_list_to_handles(&mut scope, option)?
        } else {
            let option_word = scope.get(option).as_word();
            scope.root_many(&[ncl_object::Local::from_word(option_word)])
        };
        options.apply(&mut scope, &name_text, &fields)?;
    }
    let mut option_index = 2;
    if let Some(first) = parts.as_slice().get(option_index).copied()
        && matches!(
            classify_object(scope.context(), scope.get(first).as_word()),
            ObjectRef::String(_)
        )
    {
        option_index += 1;
    }
    let mut slot_specs = Vec::new();
    while let Some(slot) = parts.as_slice().get(option_index).copied() {
        let slot_word = scope.get(slot).as_word();
        let is_option = matches!(
            ncl_object::classify_object(scope.context(), slot_word),
            ObjectRef::Symbol(_)
        ) && symbol_name_string(scope.context(), slot_word)?.starts_with(':');
        if is_option {
            break;
        }
        if slot_word.is_cons() {
            let fields = macro_list_to_handles(&mut scope, slot)?;
            slot_specs.push(defstruct_slot_spec(&mut scope, &fields)?);
        } else {
            slot_specs.push((
                scope.root(ncl_object::Local::from_word(scope.get(slot).as_word())),
                scope.root(ncl_object::Local::from_word(Word::NIL)),
                false,
            ));
        }
        option_index += 1;
    }
    let mut index = option_index;
    while let Some(option) = parts.as_slice().get(index).copied() {
        let value = parts
            .as_slice()
            .get(index + 1)
            .copied()
            .ok_or(ObjectError::TypeError)?;
        let mut words = vec![
            ncl_object::Local::from_word(scope.get(option).as_word()),
            ncl_object::Local::from_word(scope.get(value).as_word()),
        ];
        let option_name = symbol_name_string(scope.context(), scope.get(option).as_word())?;
        if matches!(option_name.as_str(), ":CONSTRUCTOR" | "CONSTRUCTOR")
            && let Some(lambda) = parts.as_slice().get(index + 2).copied()
        {
            words.push(ncl_object::Local::from_word(scope.get(lambda).as_word()));
            index += 1;
        }
        let fields = scope.root_many(&words);
        options.apply(&mut scope, &name_text, &fields)?;
        index += 2;
    }
    let DefstructOptions {
        include,
        include_overrides,
        conc_name,
        mut constructors,
        constructor_specified,
        predicate,
        copier,
        print_function,
        representation,
        named,
        initial_offset,
    } = options;
    if !constructor_specified {
        constructors.push((Some(format!("MAKE-{name_text}")), None));
    }
    let copier_name = copier.resolve(|| format!("COPY-{name_text}"));
    if let Some(representation) = representation {
        if print_function.is_some() {
            return Err(ObjectError::TypeError);
        }
        let typed = TypedDefstruct {
            name,
            definition_package,
            conc_name,
            constructors,
            predicate,
            copier_name,
            representation,
            named,
            initial_offset,
            include,
            slot_specs,
            include_overrides,
        };
        return typed
            .expand(&mut scope, runtime)
            .map(|result| scope.get(result).as_word());
    }
    if initial_offset != 0 {
        return Err(ObjectError::TypeError);
    }
    let predicate_name = predicate.resolve(|| format!("{name_text}-P"));
    let include_word = include.map_or(Word::NIL, |handle| scope.get(handle).as_word());
    let include_name = if include_word == Word::NIL {
        None
    } else {
        Some(symbol_name_string(scope.context(), include_word)?)
    };
    let parent_layout = if include_word == Word::NIL {
        None
    } else {
        runtime.structure_layout_for_symbol(scope.context(), include_word)
    };
    let superclass = if let Some(include_name) = include_name.as_deref() {
        let qualified_name = runtime
            .structure_class_name(scope.context(), include_word)
            .ok();
        parent_layout
            .and_then(|layout| runtime.structure_class(scope.context_mut(), layout))
            .or_else(|| {
                qualified_name
                    .as_deref()
                    .and_then(|name| runtime.class(scope.context_mut(), name))
            })
            .or_else(|| runtime.class(scope.context_mut(), include_name))
            .ok_or(ObjectError::TypeError)?
    } else {
        runtime
            .class(scope.context_mut(), "STRUCTURE-OBJECT")
            .ok_or(ObjectError::Layout)?
    };
    let superclass: ncl_object::Handle<'_, Word> =
        scope.root(ncl_object::Local::from_word(superclass));
    let mut direct_specs = slot_specs.clone();
    let mut include_overrides = include_overrides;
    let parent_slots = ncl_object::simple_vector_ref(
        scope.context(),
        scope.get(superclass).as_word(),
        CLASS_EFFECTIVE_SLOTS,
    )?;
    let mut inherited = Vec::new();
    for slot in 0..ncl_object::simple_vector_length(scope.context(), parent_slots)? {
        inherited.push(ncl_object::simple_vector_ref(
            scope.context(),
            parent_slots,
            slot,
        )?);
    }
    keep_inherited_read_only(&scope, &inherited, &mut include_overrides)?;
    direct_specs.extend(include_overrides);
    let descriptors = defstruct_descriptors(&mut scope, runtime, &direct_specs)?;
    let descriptor_values = descriptors
        .iter()
        .map(|handle| ncl_object::Local::from_word(scope.get(*handle).as_word()))
        .collect::<Vec<_>>();
    let rooted_descriptors = scope.root_many(&descriptor_values);
    let direct_slots = scope.make_simple_vector(runtime, &rooted_descriptors)?;
    let direct_slots_word = scope.get(direct_slots).as_word();
    let name_word = scope.get(name).as_word();
    let superclass_word = scope.get(superclass).as_word();
    let class = make_class(
        scope.context_mut(),
        runtime,
        name_word,
        superclass_word,
        direct_slots_word,
        Word::fixnum(1),
    )?;
    let class: ncl_object::Handle<'_, Word> = scope.root(ncl_object::Local::from_word(class));
    let class_word = scope.get(class).as_word();
    runtime.define_class(scope.context_mut(), name_text.clone(), class_word)?;
    let name_word = scope.get(name).as_word();
    let qualified_class_name = runtime.structure_class_name(scope.context(), name_word)?;
    let class_word = scope.get(class).as_word();
    runtime.define_class(scope.context_mut(), qualified_class_name, class_word)?;
    if let Some(print_function) = print_function {
        let key = scope.intern(runtime, "NCL", "%STRUCTURE-PRINT-FUNCTION")?;
        set_symbol_plist_property(&mut scope, runtime, name, key, print_function)?;
    }
    let effective: ncl_object::Handle<'_, Word> =
        scope.root(ncl_object::Local::from_word(ncl_object::simple_vector_ref(
            scope.context(),
            scope.get(class).as_word(),
            CLASS_EFFECTIVE_SLOTS,
        )?));
    let effective_count =
        ncl_object::simple_vector_length(scope.context(), scope.get(effective).as_word())?;
    let layout = runtime.register_structure_layout(effective_count)?;
    let name_word = scope.get(name).as_word();
    let class_word = scope.get(class).as_word();
    runtime.register_structure_class_with_parent(
        scope.context_mut(),
        layout,
        parent_layout,
        name_word,
        class_word,
    )?;
    let access = DefstructAccess::Layout(
        usize::try_from(layout.as_u32()).map_err(|_| ObjectError::TypeError)?,
    );
    let predicate = predicate_name
        .map(|name| scope.intern(runtime, &definition_package, &name))
        .transpose()?;
    let copier = copier_name
        .map(|name| scope.intern(runtime, &definition_package, &name))
        .transpose()?;
    let mut cells: ncl_object::HandleVec<'_, Word> = scope.root_many(&[]);
    for slot in 0..effective_count {
        let descriptor =
            ncl_object::simple_vector_ref(scope.context(), scope.get(effective).as_word(), slot)?;
        cells.push(&mut scope, ncl_object::Local::from_word(descriptor));
    }
    let mut forms = scope.root_many(&[]);
    defstruct_constructors(
        &mut scope,
        runtime,
        &definition_package,
        constructors,
        DefstructStorage {
            access,
            element_type: None,
        },
        &cells,
        &mut forms,
    )?;
    if let Some(predicate) = predicate {
        let object = scope.intern(runtime, "NCL", "OBJECT")?;
        let body = Sexp::List(vec![
            Sexp::Cl("%STRUCTURE-P"),
            Sexp::Atom(object),
            Sexp::Number(usize::try_from(layout.as_u32()).map_err(|_| ObjectError::TypeError)?),
        ]);
        let definition = defstruct_unary(predicate, object, body).build(&mut scope, runtime)?;
        macro_push_handle(&mut scope, &mut forms, definition);
    }
    if let Some(copier) = copier {
        let object = scope.intern(runtime, "NCL", "OBJECT")?;
        let body = Sexp::List(vec![Sexp::Cl("%STRUCTURE-COPY"), Sexp::Atom(object)]);
        let definition = defstruct_unary(copier, object, body).build(&mut scope, runtime)?;
        macro_push_handle(&mut scope, &mut forms, definition);
    }
    defstruct_accessors(
        &mut scope,
        runtime,
        &definition_package,
        &conc_name,
        access,
        &cells,
        &mut forms,
    )?;
    // The trailing element is this `progn`'s (and so `defstruct`'s own)
    // result: CLHS requires the structure *name* back, so it must be the
    // quoted symbol, not a bare one (which would compile as a read of the
    // variable of that name, which `defstruct` never binds).
    let quoted_name = quoted(&mut scope, runtime, name)?;
    macro_push_handle(&mut scope, &mut forms, quoted_name);
    let expansion = make_progn(&mut scope, runtime, &forms)?;
    // Cleared last, so that a rejected definition keeps the sequence layout.
    clear_sequence_layout(&mut scope, runtime, name)?;
    Ok(scope.get(expansion).as_word())
}
