#[derive(Clone, Copy)]
enum BuiltinArity {
    One,
    Two,
    Three,
    Four,
}

/// Allocate a class descriptor backed by an object-layer vector.
///
/// # Errors
///
/// Returns an object allocation or storage error.
pub fn make_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    direct_superclasses_word: Word,
    slots: Word,
    kind: Word,
) -> Result<Word, ObjectError> {
    let mut scope = ncl_object::Scope::new(ctx);
    let rooted = scope.root_many::<Word>(
        &[name, direct_superclasses_word, slots, kind]
            .into_iter()
            .map(ncl_object::Local::<Word>::from_word)
            .collect::<Vec<_>>(),
    );
    let mut effective = Vec::new();
    let mut rooted_iter = rooted.iter().copied();
    let name_handle = rooted_iter.next().ok_or(ObjectError::Layout)?;
    let superclass_handle = rooted_iter.next().ok_or(ObjectError::Layout)?;
    let slots_handle = rooted_iter.next().ok_or(ObjectError::Layout)?;
    let kind_handle = rooted_iter.next().ok_or(ObjectError::Layout)?;

    for superclass in direct_superclasses(scope.context(), scope.get(superclass_handle).as_word())?
    {
        let inherited = class_effective_slots(scope.context(), superclass)?;
        for slot in inherited {
            let inherited_slot_handle: ncl_object::Handle<'_, Word> =
                scope.root(ncl_object::Local::from_word(slot));
            let slot_name = slot_key(scope.context(), scope.get(inherited_slot_handle).as_word())?;
            let mut found = false;
            for candidate in &effective {
                if slot_key(scope.context(), scope.get(*candidate).as_word())? == slot_name {
                    found = true;
                    break;
                }
            }
            if !found {
                effective.push(inherited_slot_handle);
            }
        }
    }
    if scope.get(slots_handle).as_word() != Word::NIL {
        let slots_word = scope.get(slots_handle).as_word();
        for index in 0..simple_vector_length(scope.context(), slots_word)? {
            let slot = simple_vector_ref(scope.context(), slots_word, index)?;
            let direct_slot_handle: ncl_object::Handle<'_, Word> =
                scope.root(ncl_object::Local::from_word(slot));
            let key = slot_key(scope.context(), scope.get(direct_slot_handle).as_word())?;
            let mut position = None;
            for (candidate_position, candidate) in effective.iter().enumerate() {
                if slot_key(scope.context(), scope.get(*candidate).as_word())? == key {
                    position = Some(candidate_position);
                    break;
                }
            }
            if let Some(position) = position {
                let slot = effective.get_mut(position).ok_or(ObjectError::Layout)?;
                *slot = direct_slot_handle;
            } else {
                effective.push(direct_slot_handle);
            }
        }
    }

    let effective_values = effective
        .iter()
        .map(|handle| ncl_object::Local::from_word(scope.get(*handle).as_word()))
        .collect::<Vec<_>>();
    let effective_handles = scope.root_many(&effective_values);
    let effective_slots = scope.make_simple_vector(runtime, &effective_handles)?;
    let class_values = [name_handle, superclass_handle, slots_handle, kind_handle]
        .into_iter()
        .map(|handle| ncl_object::Local::from_word(scope.get(handle).as_word()))
        .chain([
            ncl_object::Local::from_word(scope.get(effective_slots).as_word()),
            ncl_object::Local::from_word(scope.get(name_handle).as_word()),
            ncl_object::Local::from_word(Word::fixnum(
                NEXT_CLASS_IDENTITY.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            )),
        ])
        .chain([ncl_object::Local::from_word(Word::NIL)])
        .collect::<Vec<_>>();
    let class_handles = scope.root_many(&class_values);
    let class = scope.make_simple_vector(runtime, &class_handles)?;
    let identity = simple_vector_ref(scope.context(), scope.get(class).as_word(), CLASS_IDENTITY)?;
    let class_word = scope.get(class).as_word();
    runtime.define_class(
        scope.context_mut(),
        class_identity_key(identity)?,
        class_word,
    )?;
    Ok(scope.get(class).as_word())
}

static NEXT_CLASS_IDENTITY: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// The registry key of a class object. No symbol name is spelled this way, so
/// `(SETF FIND-CLASS)` and class redefinition cannot replace the entry.
fn class_identity_key(identity: Word) -> Result<String, ObjectError> {
    let identity = identity.as_fixnum().ok_or(ObjectError::Layout)?;
    Ok(format!("\u{1}CLASS-OBJECT/{identity}"))
}

/// Whether `object` is the very vector that `make_class` allocated, rather than
/// a copy or an unrelated vector.
fn has_class_identity(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<bool, ObjectError> {
    if simple_vector_length(ctx, object)? <= CLASS_IDENTITY {
        return Ok(false);
    }
    let identity = simple_vector_ref(ctx, object, CLASS_IDENTITY)?;
    Ok(identity.is_fixnum() && runtime.class(ctx, &class_identity_key(identity)?) == Some(object))
}

fn slot_key(ctx: &ThreadContext, slot: Word) -> Result<Word, ObjectError> {
    let Ok(words) = ctx.read_object_words(slot, ncl_object::widetag::SIMPLE_VECTOR, 1..2) else {
        return Ok(slot);
    };
    words.first().copied().ok_or(ObjectError::Layout)
}

fn class_effective_slots(ctx: &ThreadContext, class: Word) -> Result<Vec<Word>, ObjectError> {
    let length = simple_vector_length(ctx, class)?;
    let field = if length > CLASS_EFFECTIVE_SLOTS {
        CLASS_EFFECTIVE_SLOTS
    } else {
        CLASS_SLOTS
    };
    let slots = simple_vector_ref(ctx, class, field)?;
    if slots == Word::NIL {
        return Ok(Vec::new());
    }
    (0..simple_vector_length(ctx, slots)?)
        .map(|index| simple_vector_ref(ctx, slots, index))
        .collect()
}

/// Return `CLASS-NAME` of a class descriptor.
///
/// # Errors
///
/// Returns an object layout or storage error when `class` is not a vector.
pub fn class_name(ctx: &ThreadContext, class: Word) -> Result<Word, ObjectError> {
    let field = if simple_vector_length(ctx, class)? > CLASS_PROPER_NAME {
        CLASS_PROPER_NAME
    } else {
        CLASS_NAME
    };
    simple_vector_ref(ctx, class, field)
}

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
        && simple_vector_ref(scope.context(), cache, 0)? == scope.get(generation).as_word()
        && simple_vector_ref(scope.context(), cache, 1)? == object_word
        && simple_vector_ref(scope.context(), cache, 2)?
            == simple_vector_ref(scope.context(), object_word, CLASS_IDENTITY)?
    {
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
            let class = simple_vector_ref(scope.context(), cache, index)?;
            if class != Word::NIL {
                return Ok(Some(class));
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

/// Whether `object` is a class object, even one that no longer has its name.
///
/// # Errors
///
/// Returns an object error when a descriptor cannot be read.
pub fn is_class_metaobject(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<bool, ObjectError> {
    Ok(class_object_metaclass_name(ctx, runtime, object)?.is_some())
}

/// Return the class of an object using the existing object-layer layouts.
///
/// # Errors
///
/// Returns an object layout error when the corresponding built-in class is absent.
pub fn class_of(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    object: Word,
) -> Result<Word, ObjectError> {
    if let Ok(class) = instance_class(ctx, Instance::from_word(object)) {
        return Ok(class);
    }
    if let Some(class) = class_object_metaclass(ctx, runtime, object)? {
        return Ok(class);
    }
    let name = if object == Word::NIL {
        "NULL"
    } else {
        let object_ref = classify_object(ctx, object);
        if matches!(object_ref, ObjectRef::Fixnum(_)) {
            "INTEGER"
        } else if matches!(object_ref, ObjectRef::Character(_)) {
            "CHARACTER"
        } else if matches!(object_ref, ObjectRef::Cons(_)) {
            "CONS"
        } else if matches!(object_ref, ObjectRef::Symbol(_)) {
            "SYMBOL"
        } else if matches!(object_ref, ObjectRef::String(_)) {
            "SIMPLE-STRING"
        } else if matches!(object_ref, ObjectRef::SimpleVector(_)) {
            "SIMPLE-VECTOR"
        } else if matches!(object_ref, ObjectRef::Array(_)) {
            non_simple_array_class_name(ctx, object)?
        } else if matches!(object_ref, ObjectRef::SpecializedArray(_)) {
            let is_vector = ncl_object::array_dimensions(ctx, object)?.len() == 1;
            match ncl_object::specialized_array_element_type(ctx, object)? {
                ncl_object::ArrayElementType::Bit if is_vector => "SIMPLE-BIT-VECTOR",
                ncl_object::ArrayElementType::Nil if is_vector => "SIMPLE-STRING",
                _ => "SIMPLE-ARRAY", // check-added-lines: allow(wildcard) every other element type is a plain array
            }
        } else if matches!(object_ref, ObjectRef::HashTable(_)) {
            "HASH-TABLE"
        } else if matches!(object_ref, ObjectRef::Function(_) | ObjectRef::Closure(_)) {
            if generic_function_name_for_word(ctx, runtime, object)?.is_some() {
                return runtime
                    .class(ctx, "STANDARD-GENERIC-FUNCTION")
                    .filter(|class| *class != Word::UNBOUND && *class != Word::fixnum(1)) // check-added-lines: allow(unbound) class registry placeholders
                    .ok_or(ObjectError::Layout);
            }
            if matches!(object_ref, ObjectRef::Function(_)) {
                "COMPILED-FUNCTION"
            } else {
                "FUNCTION"
            }
        } else if matches!(object_ref, ObjectRef::Package(_)) {
            "PACKAGE"
        } else if matches!(object_ref, ObjectRef::Stream(_)) {
            match ncl_lib_streams::character::stream_class(ctx, Stream::from_word(object))? {
                ncl_lib_streams::character::StreamClass::Generic => "STREAM",
                ncl_lib_streams::character::StreamClass::File => "FILE-STREAM",
                ncl_lib_streams::character::StreamClass::String => "STRING-STREAM",
                ncl_lib_streams::character::StreamClass::TwoWay => "TWO-WAY-STREAM",
                ncl_lib_streams::character::StreamClass::Broadcast => "BROADCAST-STREAM",
                ncl_lib_streams::character::StreamClass::Echo => "ECHO-STREAM",
                ncl_lib_streams::character::StreamClass::Concatenated => "CONCATENATED-STREAM",
                ncl_lib_streams::character::StreamClass::Synonym => "SYNONYM-STREAM",
            }
        } else if matches!(object_ref, ObjectRef::Readtable(_)) {
            "READTABLE"
        } else if matches!(object_ref, ObjectRef::Structure(_)) {
            if let Ok(layout) = ncl_object::structure_layout(ctx, object)
                && runtime.structure_class(ctx, layout).is_some()
            {
                return runtime
                    .structure_class(ctx, layout)
                    .ok_or(ObjectError::Layout);
            }
            "STRUCTURE-OBJECT"
        } else if matches!(object_ref, ObjectRef::Bignum(_)) {
            "BIGNUM"
        } else if matches!(object_ref, ObjectRef::Ratio(_)) {
            "RATIO"
        } else if matches!(object_ref, ObjectRef::DoubleFloat(_)) {
            "DOUBLE-FLOAT"
        } else if matches!(object_ref, ObjectRef::Complex(_)) {
            "COMPLEX"
        } else {
            "T"
        }
    };
    runtime
        .class(ctx, name)
        .or_else(|| runtime.class(ctx, "T"))
        .ok_or(ObjectError::Layout)
}

fn non_simple_array_class_name(
    ctx: &ThreadContext,
    array: Word,
) -> Result<&'static str, ObjectError> {
    if ncl_object::array_dimensions(ctx, array)?.len() != 1 {
        return Ok("ARRAY");
    }
    Ok(match ncl_arrays::array_element_type(ctx, array)? {
        ncl_object::ArrayElementType::Character | ncl_object::ArrayElementType::Nil => "STRING",
        ncl_object::ArrayElementType::Bit => "BIT-VECTOR",
        _ => "VECTOR", // check-added-lines: allow(wildcard) every other element type is a plain vector
    })
}

/// Allocate an instance with an already finalized slot vector.
///
/// # Errors
///
/// Returns an object allocation or storage error.
pub fn make_instance(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
    slots: &[Word],
) -> Result<Word, ObjectError> {
    allocate_instance(ctx, runtime, class, slots).map(Instance::as_word)
}

const fn typed_error(ctx: &mut ThreadContext, error: ncl_object::LispError) -> ObjectError {
    ctx.set_pending_lisp_error(error);
    ObjectError::TypeError
}

fn instance_arg(ctx: &mut ThreadContext, word: Word) -> Result<Instance, ObjectError> {
    match classify_object(ctx, word) {
        ObjectRef::Instance(_) => Ok(Instance::from_word(word)),
        _ => Err(typed_error(
            ctx,
            ncl_object::LispError::TypeError {
                datum: word,
                expected: ObjectType::Instance,
            },
        )),
    }
}

/// Decode a raw direct-superclass slot value into its direct parents: empty
/// at the root, one descriptor for ordinary single inheritance, or several
/// for a class with genuine multiple inheritance (for example a condition
/// class registered by `ncl-conditions` such as `simple-error`).
fn direct_superclasses(ctx: &ThreadContext, value: Word) -> Result<Vec<Word>, ObjectError> {
    if value == Word::NIL {
        return Ok(Vec::new());
    }
    if !value.is_cons() {
        return Ok(vec![value]);
    }
    let mut parents = Vec::new();
    let mut current = value;
    while current != Word::NIL {
        parents.push(car(ctx, current)?);
        current = cdr(ctx, current)?;
    }
    Ok(parents)
}

/// Whether `class` is a descriptor that `ncl-conditions` made: every class of
/// `make_class` is longer.
fn is_condition_descriptor(ctx: &ThreadContext, class: Word) -> Result<bool, ObjectError> {
    Ok(simple_vector_length(ctx, class)? <= CLASS_PROPER_NAME)
}

fn slot_exists_in_class(
    ctx: &ThreadContext,
    class: Word,
    slot_name: Word,
) -> Result<bool, ObjectError> {
    if is_condition_descriptor(ctx, class)? {
        let class = ncl_conditions::ConditionClass::from_word(class);
        return Ok(class.slot_position(ctx, slot_name)?.is_some());
    }
    let slots = simple_vector_ref(ctx, class, CLASS_SLOTS)?;
    if slots != Word::NIL {
        for index in 0..simple_vector_length(ctx, slots)? {
            let slot = simple_vector_ref(ctx, slots, index)?;
            let name = match simple_vector_length(ctx, slot) {
                Ok(length) if length >= 2 => simple_vector_ref(ctx, slot, 0)?,
                _ => slot,
            };
            if name == slot_name {
                return Ok(true);
            }
        }
    }
    let superclass = simple_vector_ref(ctx, class, CLASS_DIRECT_SUPERCLASS)?;
    for parent in direct_superclasses(ctx, superclass)? {
        if slot_exists_in_class(ctx, parent, slot_name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn slot_exists_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let class = class_of(ctx, runtime, args.required(0)?)?;
    let slot_name = args.required(1)?;
    Ok(if slot_exists_in_class(ctx, class, slot_name)? {
        Word::TRUE
    } else {
        Word::NIL
    })
}

fn class_of_builtin(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    class_of(ctx, runtime, args.required(0)?)
}

// Dispatch metadata is kept in a symbol plist rather than in a Rust-side
// registry. The latter would retain moving heap words without a GC root and
// would also duplicate the runtime's function registry.
