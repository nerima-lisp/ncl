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
    let mut scope = Scope::new(ctx);
    let class: ncl_object::Handle<'_> = scope.root(Local::from_word(args.required(0)?));
    let new_name = scope.root(Local::from_word(args.required(1)?));
    let registered = class_registered_name(scope.context(), scope.get(class).as_word())?;
    let registered = scope.root(Local::from_word(registered));
    let stored = if scope.get(registered).as_word() == scope.get(new_name).as_word() {
        new_name
    } else {
        scope.make_cons(runtime, new_name, registered)?
    };
    let class_word = scope.get(class).as_word();
    let stored = scope.get(stored).as_word();
    ncl_object::simple_vector_set(scope.context_mut(), class_word, CLASS_NAME, stored)?;
    Ok(scope.get(new_name).as_word())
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
    let entry = if new_class == Word::NIL {
        Word::UNBOUND // check-added-lines: allow(unbound) class registry placeholder
    } else {
        new_class
    };
    let mut scope = Scope::new(ctx);
    let new_class: ncl_object::Handle<'_> = scope.root(Local::from_word(new_class));
    runtime.define_class(scope.context_mut(), class_name, entry)?;
    Ok(scope.get(new_class).as_word())
}
