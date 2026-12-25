/// The dispatch cache of a generic function, on the plist of its name.
const DISPATCH_CACHE_KEY_NAME: &str = "%CLOS-DISPATCH-CACHE";
/// A cons whose car is a new object after each change of the class table.
const CLASS_GENERATION_KEY_NAME: &str = "%CLOS-CLASS-GENERATION";
/// A full cache starts again, which bounds the search of a call that misses.
const DISPATCH_CACHE_LIMIT: usize = 16;
/// The properties of a generic function name that decide its applicable methods
/// and the arguments it accepts.
const DISPATCH_PROPERTIES: [(&str, &str); 4] = [
    ("NCL", METHOD_REGISTRY_KEY_NAME),
    ("NCL", METHOD_COMBINATION_KEY_NAME),
    ("NCL", ARGUMENT_PRECEDENCE_KEY_NAME),
    ("NCL", GENERIC_FUNCTION_LAMBDA_LIST_KEY_NAME),
];

// Fields of a dispatch cache. It is valid while the class generation and the
// properties are the ones it was made with.
const CACHE_GENERATION_CELL: usize = 0;
const CACHE_GENERATION: usize = 1;
/// The number of leading arguments that methods specialize.
const CACHE_POSITIONS: usize = 2;
/// A list of `(position . value)`, one for each `EQL` specializer.
const CACHE_EQL_VALUES: usize = 3;
const CACHE_REQUIRED: usize = 4;
/// The number of required and optional parameters.
const CACHE_POSITIONAL: usize = 5;
const CACHE_VARIADIC: usize = 6;
const CACHE_ENTRIES: usize = 7;
/// The property keys, and after them the property values.
const CACHE_PROPERTY_KEYS: usize = 8;

// Fields of a cache entry.
/// The keywords the call accepts: a list, `T` for any keyword, or fixnum 0 when
/// the arguments are not keyword arguments.
const ENTRY_KEYWORDS: usize = 0;
const ENTRY_CONTINUATION: usize = 1;
/// The class of each specialized argument, and after it the element of
/// `CACHE_EQL_VALUES` that the argument matches or `NIL`.
const ENTRY_SELECTOR: usize = 2;

fn class_generation_cell<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let key = scope.intern(runtime, "NCL", CLASS_GENERATION_KEY_NAME)?;
    if let Some(cell) = symbol_plist_property(scope, key, key)? {
        return Ok(cell);
    }
    let nil = scope.root(Local::from_word(Word::NIL));
    let generation = scope.make_cons(runtime, nil, nil)?;
    let cell = scope.make_cons(runtime, generation, nil)?;
    set_symbol_plist_property(scope, runtime, key, key, cell)?;
    Ok(cell)
}

/// Invalidates every dispatch cache and class memo. Whatever changes the class that a name
/// finds, or the superclasses of a class, calls this after the change.
fn advance_class_generation(scope: &mut Scope<'_>, runtime: &Runtime) -> Result<(), ObjectError> {
    let cell = class_generation_cell(scope, runtime)?;
    let nil = scope.root(Local::from_word(Word::NIL));
    let next = scope.make_cons(runtime, nil, nil)?;
    let [cell, next] = [cell, next].map(|handle| scope.get(handle).as_word());
    ncl_object::rplaca(scope.context_mut(), cell, next).map(|_| ())
}

fn cache_count(ctx: &ThreadContext, cache: Word, field: usize) -> Result<usize, ObjectError> {
    let count = simple_vector_ref(ctx, cache, field)?
        .as_fixnum()
        .ok_or(ObjectError::Layout)?;
    usize::try_from(count).map_err(|_| ObjectError::Layout)
}

/// The values of `DISPATCH_PROPERTIES` on `plist`; `NIL` stands for an absent one.
fn dispatch_properties(
    ctx: &ThreadContext,
    mut plist: Word,
    keys: [Word; DISPATCH_PROPERTIES.len()],
) -> Result<[Word; DISPATCH_PROPERTIES.len()], ObjectError> {
    let mut values = [Word::NIL; DISPATCH_PROPERTIES.len()];
    while plist != Word::NIL {
        let indicator = car(ctx, plist)?;
        let value_cell = cdr(ctx, plist)?;
        for (key, value) in keys.iter().zip(&mut values) {
            if *key == indicator {
                *value = car(ctx, value_cell)?;
            }
        }
        plist = cdr(ctx, value_cell)?;
    }
    Ok(values)
}

fn dispatch_cache_is_current(
    ctx: &ThreadContext,
    name: Word,
    cache: Word,
) -> Result<bool, ObjectError> {
    let cell = simple_vector_ref(ctx, cache, CACHE_GENERATION_CELL)?;
    if car(ctx, cell)? != simple_vector_ref(ctx, cache, CACHE_GENERATION)? {
        return Ok(false);
    }
    let mut keys = [Word::NIL; DISPATCH_PROPERTIES.len()];
    for (index, key) in keys.iter_mut().enumerate() {
        *key = simple_vector_ref(ctx, cache, CACHE_PROPERTY_KEYS + index)?;
    }
    let values = dispatch_properties(ctx, ncl_object::symbol_plist(ctx, name)?, keys)?;
    let first_value = CACHE_PROPERTY_KEYS + keys.len();
    for (index, value) in values.into_iter().enumerate() {
        if value != simple_vector_ref(ctx, cache, first_value + index)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The class generation and the values of `DISPATCH_PROPERTIES` on `name`.
///
/// A call takes them before it selects methods. When another thread changes one
/// of them during the selection, what the call stores is out of date already.
fn dispatch_state<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let cell = class_generation_cell(scope, runtime)?;
    let keys = intern_names(scope, runtime, DISPATCH_PROPERTIES)?;
    let keys = keys.map(|key| scope.get(key).as_word());
    let plist = ncl_object::symbol_plist(scope.context(), scope.get(name).as_word())?;
    let mut words = vec![car(scope.context(), scope.get(cell).as_word())?];
    words.extend(dispatch_properties(scope.context(), plist, keys)?);
    Ok(root_words(scope, &words))
}

/// Whether `cache` was made with `state`.
fn dispatch_cache_has_state(
    ctx: &ThreadContext,
    cache: Word,
    state: &[Word],
) -> Result<bool, ObjectError> {
    let first_value = CACHE_PROPERTY_KEYS + DISPATCH_PROPERTIES.len();
    let fields = std::iter::once(CACHE_GENERATION).chain(first_value..);
    for (field, word) in fields.zip(state) {
        if simple_vector_ref(ctx, cache, field)? != *word {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The element of `CACHE_EQL_VALUES` that `argument` matches at `position`.
fn matched_eql_value(
    ctx: &ThreadContext,
    cache: Word,
    position: usize,
    argument: Word,
) -> Result<Word, ObjectError> {
    let position = i64::try_from(position).map_err(|_| ObjectError::Layout)?;
    let mut values = simple_vector_ref(ctx, cache, CACHE_EQL_VALUES)?;
    while values != Word::NIL {
        let candidate = car(ctx, values)?;
        if car(ctx, candidate)? == Word::fixnum(position)
            && ncl_lib_numbers::eql_words(ctx, argument, cdr(ctx, candidate)?)
        {
            return Ok(candidate);
        }
        values = cdr(ctx, values)?;
    }
    Ok(Word::NIL)
}

/// What decides the applicable methods of a call, or `None` when it has fewer
/// arguments than the methods specialize.
fn dispatch_selector<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    cache: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
) -> Result<Option<ncl_object::HandleVec<'ctx>>, ObjectError> {
    let cache_word = scope.get(cache).as_word();
    let positions = cache_count(scope.context(), cache_word, CACHE_POSITIONS)?;
    let Some(specialized) = arguments.as_slice().get(..positions) else {
        return Ok(None);
    };
    let mut selector = scope.root_many(&[]);
    for (position, argument) in specialized.iter().copied().enumerate() {
        let argument_word = scope.get(argument).as_word();
        let class = class_of(scope.context_mut(), runtime, argument_word)?;
        selector.push(scope, Local::from_word(class));
        let [cache_word, argument_word] =
            [cache, argument].map(|handle| scope.get(handle).as_word());
        let value = matched_eql_value(scope.context(), cache_word, position, argument_word)?;
        selector.push(scope, Local::from_word(value));
    }
    Ok(Some(selector))
}

fn find_dispatch_entry(
    ctx: &ThreadContext,
    cache: Word,
    selector: &[Word],
) -> Result<Option<Word>, ObjectError> {
    let mut entries = simple_vector_ref(ctx, cache, CACHE_ENTRIES)?;
    while entries != Word::NIL {
        let entry = car(ctx, entries)?;
        let mut matches = true;
        for (index, word) in selector.iter().enumerate() {
            if simple_vector_ref(ctx, entry, ENTRY_SELECTOR + index)? != *word {
                matches = false;
                break;
            }
        }
        if matches {
            return Ok(Some(entry));
        }
        entries = cdr(ctx, entries)?;
    }
    Ok(None)
}

/// Whether the call surely passes `check_generic_call`. A call that may not
/// pass goes through that function, which reports the error.
fn dispatch_entry_accepts(
    ctx: &ThreadContext,
    cache: Word,
    entry: Word,
    arguments: &[Word],
) -> Result<bool, ObjectError> {
    let supplied = arguments.len();
    if supplied < cache_count(ctx, cache, CACHE_REQUIRED)? {
        return Ok(false);
    }
    let positional = cache_count(ctx, cache, CACHE_POSITIONAL)?;
    if supplied <= positional {
        return Ok(true);
    }
    if simple_vector_ref(ctx, cache, CACHE_VARIADIC)? == Word::NIL {
        return Ok(false);
    }
    let keywords = simple_vector_ref(ctx, entry, ENTRY_KEYWORDS)?;
    if keywords == Word::fixnum(0) {
        return Ok(true);
    }
    let (pairs, remainder) = arguments.get(positional..).unwrap_or(&[]).as_chunks::<2>();
    if !remainder.is_empty() || keywords == Word::TRUE {
        return Ok(remainder.is_empty());
    }
    let accepted = form_elements(ctx, keywords)?;
    Ok(pairs.iter().all(|[key, _]| accepted.contains(key)))
}

/// The continuation that an earlier call with the same selector stored.
fn cached_continuation<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let key = scope.intern(runtime, "NCL", DISPATCH_CACHE_KEY_NAME)?;
    let Some(cache) = current_dispatch_cache(scope, name, key)? else {
        return Ok(None);
    };
    let Some(selector) = dispatch_selector(scope, runtime, cache, arguments)? else {
        return Ok(None);
    };
    let selector = handle_words(scope, &selector);
    let arguments = handle_words(scope, arguments);
    let cache = scope.get(cache).as_word();
    let ctx = scope.context();
    let Some(entry) = find_dispatch_entry(ctx, cache, &selector)? else {
        return Ok(None);
    };
    if !dispatch_entry_accepts(ctx, cache, entry, &arguments)? {
        return Ok(None);
    }
    let continuation = simple_vector_ref(ctx, entry, ENTRY_CONTINUATION)?;
    Ok(Some(scope.root(Local::from_word(continuation))))
}

fn root_words<'ctx>(scope: &mut Scope<'ctx>, words: &[Word]) -> ncl_object::HandleVec<'ctx> {
    scope.root_many(
        &words
            .iter()
            .copied()
            .map(Local::from_word)
            .collect::<Vec<_>>(),
    )
}

fn handle_words<'ctx>(scope: &Scope<'ctx>, handles: &ncl_object::HandleVec<'ctx>) -> Vec<Word> {
    handles
        .iter()
        .map(|handle| scope.get(*handle).as_word())
        .collect()
}

fn current_dispatch_cache<'ctx>(
    scope: &mut Scope<'ctx>,
    name: ncl_object::Handle<'ctx>,
    key: ncl_object::Handle<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let Some(cache) = symbol_plist_property(scope, name, key)? else {
        return Ok(None);
    };
    let [name, cache_word] = [name, cache].map(|handle| scope.get(handle).as_word());
    if cache_word == Word::NIL {
        return Ok(None);
    }
    Ok(dispatch_cache_is_current(scope.context(), name, cache_word)?.then_some(cache))
}

/// The number of arguments that `entries` specialize, and their `EQL` values as
/// `CACHE_EQL_VALUES` keeps them.
fn specialized_positions<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    entries: &ncl_object::HandleVec<'ctx>,
) -> Result<(usize, ncl_object::Handle<'ctx>), ObjectError> {
    let mut count = 0;
    let mut pairs = scope.root_many(&[]);
    for entry in entries.iter().copied() {
        let entry = scope.get(entry).as_word();
        let specializers = car(scope.context(), entry)?;
        let specializers = scope.root(Local::from_word(specializers));
        let specializers = dispatch_list_to_handles(scope, specializers)?;
        count = count.max(specializers.len());
        for (position, specializer) in specializers.iter().copied().enumerate() {
            let specializer = scope.get(specializer).as_word();
            let designator = specializer_designator(scope.context_mut(), runtime, specializer)?;
            if let Some(value) = dispatch_eql_specializer(scope.context(), designator)? {
                let value = scope.root(Local::from_word(value));
                let position = i64::try_from(position).map_err(|_| ObjectError::Layout)?;
                let position = scope.root(Local::from_word(Word::fixnum(position)));
                let pair = scope.make_cons(runtime, position, value)?;
                dispatch_push_handle(scope, &mut pairs, pair);
            }
        }
    }
    let pairs = scope.make_list(runtime, &pairs)?;
    Ok((count, pairs))
}

/// Gives the generic function `name` an empty cache for `entries`, its methods in
/// `state`.
fn new_dispatch_cache<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    key: ncl_object::Handle<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
    state: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let cell = class_generation_cell(scope, runtime)?;
    let (positions, eql_values) = specialized_positions(scope, runtime, entries)?;
    let (required, positional, variadic) = match generic_lambda_list(scope, runtime, name)? {
        Some(lambda_list) => {
            let shape = lambda_shape(scope, runtime, lambda_list)?;
            let positional = shape.required + shape.optional;
            (shape.required, positional, shape.rest || shape.key)
        }
        None => (0, 0, true),
    };
    let property_keys = intern_names(scope, runtime, DISPATCH_PROPERTIES)?;
    let count = |count: usize| {
        i64::try_from(count)
            .map(Word::fixnum)
            .map_err(|_| ObjectError::Layout)
    };
    let [positions, required, positional] =
        [count(positions)?, count(required)?, count(positional)?];
    let variadic = if variadic { Word::TRUE } else { Word::NIL };
    let state = handle_words(scope, state);
    let (generation, property_values) = state.split_first().ok_or(ObjectError::Layout)?;
    let mut words = vec![
        scope.get(cell).as_word(),
        *generation,
        positions,
        scope.get(eql_values).as_word(),
        required,
        positional,
        variadic,
        Word::NIL,
    ];
    words.extend(property_keys.map(|key| scope.get(key).as_word()));
    words.extend_from_slice(property_values);
    let fields = root_words(scope, &words);
    let cache = scope.make_simple_vector(runtime, &fields)?;
    set_symbol_plist_property(scope, runtime, name, key, cache)?;
    Ok(cache)
}

/// The `ENTRY_KEYWORDS` of a call to `name` with `arguments`.
fn dispatch_entry_keywords<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let unchecked = scope.root(Local::from_word(Word::fixnum(0)));
    let Some(lambda_list) = generic_lambda_list(scope, runtime, name)? else {
        return Ok(unchecked);
    };
    let generic = lambda_shape(scope, runtime, lambda_list)?;
    if !generic.rest && !generic.key {
        return Ok(unchecked);
    }
    let applicable =
        lib_dispatch_selection::applicable_entries(scope, runtime, name, arguments, entries)?;
    match call_keywords(scope, runtime, generic, applicable)? {
        CallKeywords::Unchecked => Ok(unchecked),
        CallKeywords::Any => Ok(scope.root(Local::from_word(Word::TRUE))),
        CallKeywords::Only(keywords) => {
            let mut accepted = scope.root_many(&[]);
            for keyword in keywords {
                dispatch_push_handle(scope, &mut accepted, keyword);
            }
            scope.make_list(runtime, &accepted)
        }
    }
}

/// Stores the `continuation` of a call to the generic function `name`, whose
/// methods in `state` are `entries`.
fn cache_continuation<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    name: ncl_object::Handle<'ctx>,
    arguments: &ncl_object::HandleVec<'ctx>,
    entries: &ncl_object::HandleVec<'ctx>,
    state: &ncl_object::HandleVec<'ctx>,
    continuation: ncl_object::Handle<'ctx>,
) -> Result<(), ObjectError> {
    let key = scope.intern(runtime, "NCL", DISPATCH_CACHE_KEY_NAME)?;
    // `set_method_registry` reserves the property. A call only replaces its value,
    // because another thread may be adding a property to the same plist.
    let Some(stored) = symbol_plist_property(scope, name, key)? else {
        return Ok(());
    };
    let state_words = handle_words(scope, state);
    let stored_word = scope.get(stored).as_word();
    let usable = stored_word != Word::NIL
        && dispatch_cache_has_state(scope.context(), stored_word, &state_words)?;
    let cache = if usable {
        stored
    } else {
        new_dispatch_cache(scope, runtime, name, key, entries, state)?
    };
    let Some(selector) = dispatch_selector(scope, runtime, cache, arguments)? else {
        return Ok(());
    };
    // A call that its entry does not surely accept comes here every time.
    let selector_words = handle_words(scope, &selector);
    let cache_word = scope.get(cache).as_word();
    if find_dispatch_entry(scope.context(), cache_word, &selector_words)?.is_some() {
        return Ok(());
    }
    let keywords = dispatch_entry_keywords(scope, runtime, name, arguments, entries)?;
    let mut fields = scope.root_many(&[]);
    // check-added-lines: allow(index) Array literal, not indexing.
    for field in [keywords, continuation]
        .into_iter()
        .chain(selector.iter().copied())
    {
        dispatch_push_handle(scope, &mut fields, field);
    }
    let entry = scope.make_simple_vector(runtime, &fields)?;
    let previous = simple_vector_ref(scope.context(), scope.get(cache).as_word(), CACHE_ENTRIES)?;
    let full = form_elements(scope.context(), previous)?.len() >= DISPATCH_CACHE_LIMIT;
    let previous = if full { Word::NIL } else { previous };
    let previous = scope.root(Local::from_word(previous));
    let stored = scope.make_cons(runtime, entry, previous)?;
    let [cache, stored] = [cache, stored].map(|handle| scope.get(handle).as_word());
    ncl_object::simple_vector_set(scope.context_mut(), cache, CACHE_ENTRIES, stored)
}

#[cfg(test)]
#[path = "tests/dispatch_cache_tests.rs"]
mod dispatch_cache_tests;
