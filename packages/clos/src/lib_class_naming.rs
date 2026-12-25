/// `(SETF SLOT-VALUE)`, `(SETF CLASS-NAME)` and `(SETF FIND-CLASS)` as short
/// form DEFSETF definitions.
const SETF_WRITERS: [(&str, &str); 3] = [
    ("SLOT-VALUE", "SLOT-VALUE-SET"),
    ("CLASS-NAME", "%CLASS-NAME-SET"),
    ("FIND-CLASS", "%FIND-CLASS-SET"),
];

fn register_setf_writers(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<(), ObjectError> {
    let mut scope = Scope::new(ctx);
    let key = scope.intern(runtime, "NCL", "DEFINITION")?;
    for (reader, writer) in SETF_WRITERS {
        let reader = scope.intern(runtime, COMMON_LISP, reader)?;
        let writer = scope.intern(runtime, COMMON_LISP, writer)?;
        let writer_word = scope.get(writer).as_word();
        let writers = scope.root_many(&[Local::<Word>::from_word(writer_word)]);
        let definition = scope.make_list(runtime, &writers)?;
        set_symbol_plist_property(&mut scope, runtime, reader, key, definition)?;
    }
    Ok(())
}

fn require_symbol(ctx: &mut ThreadContext, word: Word) -> Result<(), ObjectError> {
    if word == Word::NIL || word == Word::TRUE {
        return Ok(());
    }
    if matches!(classify_object(ctx, word), ObjectRef::Symbol(_)) {
        return Ok(());
    }
    Err(typed_error(
        ctx,
        ncl_object::LispError::TypeError {
            datum: word,
            expected: ObjectType::Symbol,
        },
    ))
}

/// `(%CLASS-NAME-SET class new-name)`.
fn set_class_name_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    require_symbol(ctx, args.required(1)?)?;
    if !is_class_metaobject(ctx, runtime, args.required(0)?)? {
        return Err(ObjectError::TypeError);
    }
    let class = args.required(0)?;
    let new_name = args.required(1)?;
    // Descriptors built outside `make_class` have no field for a new name.
    if simple_vector_length(ctx, class)? <= CLASS_PROPER_NAME {
        return Err(ObjectError::TypeError);
    }
    ncl_object::simple_vector_set(ctx, class, CLASS_PROPER_NAME, new_name)?;
    Ok(new_name)
}

/// `(%FIND-CLASS-SET name [errorp [environment]] new-class)`.
fn set_find_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    require_symbol(ctx, name)?;
    let new_class = args
        .as_slice()
        .last()
        .copied()
        .ok_or(ObjectError::TypeError)?;
    if new_class != Word::NIL && !is_class_metaobject(ctx, runtime, new_class)? {
        return Err(ObjectError::TypeError);
    }
    // NIL is also a symbol, but its name is taken by the NULL class lookup.
    if name == Word::NIL || name == Word::TRUE {
        return Err(ObjectError::TypeError);
    }
    let class_name = symbol_name_string(ctx, name)?;
    // DEFSTRUCT also registers `PACKAGE::NAME`, which lookup consults first.
    let qualified_name = runtime
        .structure_class_name(ctx, name)
        .ok()
        .filter(|qualified| runtime.class(ctx, qualified).is_some());
    runtime.leave_structure_type_to_classes(ctx, name)?;
    let mut scope = Scope::new(ctx);
    let new_class: ncl_object::Handle<'_> = scope.root(Local::from_word(new_class));
    for key in std::iter::once(class_name).chain(qualified_name) {
        let entry = if scope.get(new_class).as_word() == Word::NIL {
            Word::UNBOUND // check-added-lines: allow(unbound) class registry placeholder
        } else {
            scope.get(new_class).as_word()
        };
        runtime.define_class(scope.context_mut(), key, entry)?;
    }
    advance_class_generation(&mut scope, runtime)?;
    Ok(scope.get(new_class).as_word())
}

/// `(%CLOS-NAME-STRUCTURE-CLASS 'name layout)`: gives the class of `layout` its
/// name. DEFSTRUCT makes the class when it expands, for the `:INCLUDE` options
/// of the same file, but FIND-CLASS finds it only once this has registered the
/// name with its package.
fn name_structure_class_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let name = args.required(0)?;
    let layout = args.required(1).and_then(layout_argument)?;
    let class_name = symbol_name_string(ctx, name)?;
    let qualified_name = runtime.structure_class_name(ctx, name)?;
    // check-added-lines: allow(index) Array literal, not indexing.
    for key in [class_name, qualified_name] {
        let class = runtime.structure_class(ctx, layout).ok_or(ObjectError::Layout)?;
        runtime.define_class(ctx, key, class)?;
    }
    advance_class_generation(&mut Scope::new(ctx), runtime)?;
    Ok(Word::NIL)
}
