/// The name in the class table of the class of `object`, or `None` when `object`
/// is not a class object.
fn class_object_metaclass_name(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<&'static str>, ObjectError> {
    if !matches!(classify_object(ctx, object), ObjectRef::SimpleVector(_)) {
        return Ok(None);
    }
    let mut scope = Scope::new(ctx);
    let object: ncl_object::Handle<'_, Word> = scope.root(Local::from_word(object));
    let object_word = scope.get(object).as_word();
    let length = simple_vector_length(scope.context(), object_word)?;
    if length < 3 {
        return Ok(None);
    }
    if !has_class_identity(scope.context_mut(), runtime, object_word)? {
        // Descriptors built outside `make_class` are identified by their name.
        let object_word = scope.get(object).as_word();
        let name_word = simple_vector_ref(scope.context(), object_word, CLASS_NAME)?;
        let name = match classify_object(scope.context(), name_word) {
            ObjectRef::Symbol(_) => symbol_name_string(scope.context(), name_word)?,
            ObjectRef::String(_) => {
                let length = ncl_object::string_length(scope.context(), name_word)?;
                (0..length)
                    .map(|index| ncl_object::string_ref(scope.context(), name_word, index))
                    .collect::<Result<String, _>>()?
            }
            _ => return Ok(None), // check-added-lines: allow(wildcard) a class name must be a symbol or string
        };
        let registered = runtime.class(scope.context_mut(), &name);
        if registered != Some(scope.get(object).as_word()) {
            return Ok(None);
        }
    }
    let object_word = scope.get(object).as_word();
    if is_condition_descriptor(scope.context(), object_word)? {
        return Ok(Some(CONDITION_CLASS_KEY));
    }
    Ok(
        match simple_vector_ref(scope.context(), object_word, CLASS_KIND)? {
            kind if kind == Word::fixnum(0) => Some("BUILT-IN-CLASS"),
            kind if kind == Word::fixnum(1) => Some("STRUCTURE-CLASS"),
            Word::NIL | mop::FORWARD_REFERENCED_KIND => Some("STANDARD-CLASS"),
            _ => None, // check-added-lines: allow(wildcard) reject unknown class-kind markers
        },
    )
}

fn class_object_metaclass(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Option<Word>, ObjectError> {
    const CACHE: &str = "%CLOS-OBJECT-METACLASS";
    const METACLASSES: [&str; 3] = ["BUILT-IN-CLASS", "STRUCTURE-CLASS", "STANDARD-CLASS"];
    if !matches!(classify_object(ctx, object), ObjectRef::SimpleVector(_)) {
        return Ok(None);
    }
    let mut scope = Scope::new(ctx);
    let object = scope.root::<Word>(Local::from_word(object));
    let generation = runtime.library_word(CLASS_GENERATION_KEY_NAME)
        .and_then(|cell| car(scope.context(), cell).ok());
    let generation = generation.map(|word| scope.root::<Word>(Local::from_word(word)));
    let object_word = scope.get(object).as_word();
    if let (Some(generation), Some(cache)) = (generation, runtime.library_word(CACHE))
        && simple_vector_length(scope.context(), object_word)? > CLASS_IDENTITY
    {
        let fields = simple_vector_words(scope.context(), cache)?;
        let current = *fields.first().ok_or(ObjectError::TypeError)?
            == scope.get(generation).as_word()
            && *fields.get(1).ok_or(ObjectError::TypeError)? == object_word
            && *fields.get(2).ok_or(ObjectError::TypeError)?
                == simple_vector_ref(scope.context(), object_word, CLASS_IDENTITY)?;
        if current {
            let kind = simple_vector_ref(scope.context(), object_word, CLASS_KIND)?;
            let index = if kind == Word::fixnum(0) {
                Some(3)
            } else if kind == Word::fixnum(1) {
                Some(4)
            } else if kind == Word::NIL || kind == mop::FORWARD_REFERENCED_KIND {
                Some(5)
            } else {
                None
            };
            if let Some(index) = index {
                let class = *fields.get(index).ok_or(ObjectError::TypeError)?;
                if class != Word::NIL {
                    return Ok(Some(class));
                }
            }
        }
    }
    let Some(name) = class_object_metaclass_name(scope.context_mut(), runtime, object_word)? else {
        return Ok(None);
    };
    let class = runtime
        .class(scope.context_mut(), name)
        .filter(|class| *class != Word::UNBOUND && *class != Word::fixnum(1)) // check-added-lines: allow(unbound) class registry placeholders
        .ok_or(ObjectError::Layout)?;
    let class = scope.root::<Word>(Local::from_word(class));
    let object_word = scope.get(object).as_word();
    if let Some(generation) = generation
        && simple_vector_length(scope.context(), object_word)? > CLASS_IDENTITY
        && has_class_identity(scope.context_mut(), runtime, object_word)?
    {
        let object_word = scope.get(object).as_word();
        let identity = simple_vector_ref(scope.context(), object_word, CLASS_IDENTITY)?;
        let mut words = vec![scope.get(generation).as_word(), object_word, identity];
        for name in METACLASSES {
            let metaclass = runtime.class(scope.context_mut(), name)
                .filter(|class| *class != Word::UNBOUND && *class != Word::fixnum(1)) // check-added-lines: allow(unbound) class registry placeholders
                .unwrap_or(Word::NIL);
            words.push(metaclass);
        }
        let words = root_words(&mut scope, &words);
        if let Ok(cache) = scope.make_simple_vector(runtime, &words) {
            runtime.register_library_word(CACHE, scope.get(cache).as_word());
        }
    }
    Ok(Some(scope.get(class).as_word()))
}

