include!("lib_dispatch_lookup.rs");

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

fn class_generation_cell<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    if let Some(cell) = runtime.library_word(CLASS_GENERATION_KEY_NAME) {
        return Ok(scope.root(Local::from_word(cell)));
    }
    let nil = scope.root(Local::from_word(Word::NIL));
    let generation = scope.make_cons(runtime, nil, nil)?;
    let cell = scope.make_cons(runtime, generation, nil)?;
    runtime.register_library_word(CLASS_GENERATION_KEY_NAME, scope.get(cell).as_word());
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

/// The class generation, the name of the method combination of `name` and its
/// property list, and the values of `DISPATCH_PROPERTIES` on `name`.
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
    let generation = car(scope.context(), scope.get(cell).as_word())?;
    let plist = ncl_object::symbol_plist(scope.context(), scope.get(name).as_word())?;
    let (_, values) = property_cells(scope.context(), plist, keys)?;
    let [_, combination, _, _] = values;
    let combination = car(scope.context(), combination)?;
    let mut words = vec![
        generation,
        combination,
        combination_plist(scope.context(), combination)?,
    ];
    words.extend(values);
    Ok(root_words(scope, &words))
}

/// Whether `cache` was made with `state`.
fn dispatch_cache_has_state(cache: &DispatchCache, state: &[Word]) -> bool {
    [cache.generation, cache.combination, cache.combination_plist]
        .iter()
        .chain(&cache.values)
        .eq(state)
}

/// Whether a call can store its methods. A continuation carries out the standard
/// combination and the other combinations of the standard, unless a program has
/// defined one of them again: `DEFINE-METHOD-COMBINATION` adds these properties.
fn combination_is_cacheable<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    combination: ncl_object::Handle<'ctx>,
    kind: MethodCombination,
) -> Result<bool, ObjectError> {
    if kind == MethodCombination::Standard {
        return Ok(true);
    }
    let names = [
        ("NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME),
        ("NCL", SHORT_METHOD_COMBINATION_KEY_NAME),
    ];
    for key in intern_names(scope, runtime, names)? {
        if symbol_plist_property(scope, combination, key)?.is_some() {
            return Ok(false);
        }
    }
    Ok(true)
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

/// The number of arguments that `entries` specialize, and the position and the
/// value of each `EQL` specializer.
fn specialized_positions<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    entries: &ncl_object::HandleVec<'ctx>,
) -> Result<(usize, ncl_object::HandleVec<'ctx>), ObjectError> {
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
                pairs.push(scope, Local::from_word(count_word(position)?));
                pairs.push(scope, Local::from_word(value));
            }
        }
    }
    Ok((count, pairs))
}

/// Whether a method of one of `generics`, which are `COMMON-LISP` names, has an
/// `EQL` specializer for its first argument.
fn has_method_for_one_object(
    scope: &mut Scope<'_>,
    runtime: &Runtime,
    generics: &[&str],
) -> Result<bool, ObjectError> {
    let first = count_word(0)?;
    for generic in generics {
        let name = existing_or_intern(scope, runtime, COMMON_LISP, generic)?;
        let registry = method_registry(scope, runtime, name)?;
        let entries = dispatch_list_to_handles(scope, registry)?;
        let (_, eql_values) = specialized_positions(scope, runtime, &entries)?;
        let eql_values = handle_words(scope, &eql_values);
        let mut positions = eql_values.iter().step_by(2);
        if positions.any(|position| *position == first) {
            return Ok(true);
        }
    }
    Ok(false)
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
    let eql_length = eql_values.len();
    let eql_values = scope.make_simple_vector(runtime, &eql_values)?;
    let (required, positional, variadic) = match generic_lambda_list(scope, runtime, name)? {
        Some(lambda_list) => {
            let shape = lambda_shape(scope, runtime, lambda_list)?;
            let positional = shape.required + shape.optional;
            (shape.required, positional, shape.rest || shape.key)
        }
        None => (0, 0, true),
    };
    let property_keys = intern_names(scope, runtime, DISPATCH_PROPERTIES)?;
    let state = handle_words(scope, state);
    let Some((&[generation, combination, combination_plist], property_values)) =
        state.split_first_chunk()
    else {
        return Err(ObjectError::Layout);
    };
    let [cell, eql_values] = [cell, eql_values].map(|handle| scope.get(handle).as_word());
    let head: [Word; CACHE_FIELDS] = [
        // check-added-lines: allow(unbound) marks the vector as a dispatch cache
        Word::UNBOUND,
        cell,
        generation,
        combination,
        combination_plist,
        count_word(positions)?,
        count_word(required)?,
        count_word(positional)?,
        flag_word(variadic),
        eql_values,
        count_word(eql_length)?,
        Word::NIL,
        count_word(0)?,
        // The first call finds the conses of the properties.
        Word::NIL,
    ];
    let mut words = head.to_vec();
    words.extend([Word::NIL; CACHE_PROPERTIES]);
    words.extend_from_slice(property_values);
    words.extend(property_keys.map(|key| scope.get(key).as_word()));
    let fields = root_words(scope, &words);
    let cache = scope.make_simple_vector(runtime, &fields)?;
    set_symbol_plist_property(scope, runtime, name, key, cache)?;
    Ok(cache)
}

/// The keywords that a call to `name` with `arguments` accepts, as
/// `dispatch_entry_accepts` takes them.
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
            scope.make_simple_vector(runtime, &accepted)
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
    let usable = DispatchCache::read(scope.context(), scope.get(stored).as_word())?
        .is_some_and(|cache| dispatch_cache_has_state(&cache, &handle_words(scope, state)));
    let vector = if usable {
        stored
    } else {
        new_dispatch_cache(scope, runtime, name, key, entries, state)?
    };
    let read_cache = |scope: &Scope<'ctx>| {
        DispatchCache::read(scope.context(), scope.get(vector).as_word())?
            .ok_or(ObjectError::Layout)
    };
    let positions = read_cache(scope)?.positions;
    let classes = selector_classes(scope, runtime, arguments, positions)?;
    let cache = read_cache(scope)?;
    let argument_words = handle_words(scope, arguments);
    let class_words = handle_words(scope, &classes);
    let ctx = scope.context();
    let Some(selector) = dispatch_selector(ctx, &cache, &argument_words, Some(&class_words))?
    else {
        return Ok(());
    };
    // A call that its entry does not surely accept comes here every time.
    if find_dispatch_entry(&cache, &cache.entry_words(ctx)?, &selector).is_some() {
        return Ok(());
    }
    let selector = root_words(scope, &selector);
    let keywords = dispatch_entry_keywords(scope, runtime, name, arguments, entries)?;

    let cache = read_cache(scope)?;
    let ctx = scope.context();
    let known = cache.entry_words(ctx)?;
    let continuation = scope.get(continuation).as_word();
    let (is_core, function, next, builtin) = match selected_call(ctx, runtime, continuation)? {
        SelectedCall::Method {
            function,
            next,
            builtin,
        } => (false, function, next, builtin),
        SelectedCall::Core(core) => (true, core, Word::NIL, false),
    };
    let full = known.len() >= DISPATCH_CACHE_LIMIT * cache.entry_width();
    let mut words = handle_words(scope, &selector);
    words.extend([
        scope.get(keywords).as_word(),
        flag_word(is_core),
        function,
        next,
        flag_word(builtin),
    ]);
    if !full {
        words.extend(known);
    }
    let length = count_word(words.len())?;
    let words = root_words(scope, &words);
    let entries = scope.make_simple_vector(runtime, &words)?;
    let [vector, entries] = [vector, entries].map(|handle| scope.get(handle).as_word());
    scope.context_mut().write_object_words(
        vector,
        ncl_object::widetag::SIMPLE_VECTOR,
        1 + CACHE_ENTRIES,
        [entries, length].into_iter(),
    )
}

#[cfg(test)]
#[path = "tests/dispatch_cache_tests.rs"]
mod dispatch_cache_tests;
