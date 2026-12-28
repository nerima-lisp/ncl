/// A full memo starts again, which bounds the search of a class that misses.
const CLASS_MEMO_LIMIT: usize = 64;

// A memo holds the cons of the class generation, that generation, the property
// key of a method registry, the name and the registry of each generic function,
// and then each class with its entry. An entry is valid while they are the ones
// that the memo was made with.
const MEMO_FIELDS: usize = 3;

// An entry holds the value, and then each class of the class precedence list
// with its `DEFINITION_FIELDS`. It is valid while the classes have these fields.
const DEFINITION_WIDTH: usize = DEFINITION_FIELDS.len() + 1;

/// The class fields that a memo entry keeps for each class.
const DEFINITION_FIELDS: [usize; 4] = [
    CLASS_DIRECT_SUPERCLASS,
    CLASS_SLOTS,
    CLASS_EFFECTIVE_SLOTS,
    CLASS_DEFAULT_INITARGS,
];

/// The `DEFINITION_FIELDS` of `class`, or `None` when it is not a complete class
/// descriptor.
fn class_definition(ctx: &ThreadContext, class: Word) -> Option<[Word; DEFINITION_FIELDS.len()]> {
    let tag = ncl_object::widetag::SIMPLE_VECTOR;
    let words = ctx
        .read_object_words(class, tag, 1..CLASS_DEFAULT_INITARGS + 2)
        .ok()?;
    let mut fields = [Word::NIL; DEFINITION_FIELDS.len()];
    for (field, index) in fields.iter_mut().zip(DEFINITION_FIELDS) {
        *field = *words.get(index)?;
    }
    Some(fields)
}

/// Each class of the precedence list of `class` and its `DEFINITION_FIELDS`, or
/// `None` when `class` has no such list or one of them is not a complete class
/// descriptor.
fn class_definitions(ctx: &ThreadContext, class: Word) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    for ancestor in mop::class_precedence_order(ctx, class).ok()? {
        words.push(ancestor);
        words.extend(class_definition(ctx, ancestor)?);
    }
    Some(words)
}

/// The value after `indicator` on the property list of `symbol`, or `NIL`.
fn plist_value(ctx: &ThreadContext, symbol: Word, indicator: Word) -> Result<Word, ObjectError> {
    let mut plist = ncl_object::symbol_plist(ctx, symbol)?;
    while plist != Word::NIL {
        let value_cell = cdr(ctx, plist)?;
        if car(ctx, plist)? == indicator {
            return car(ctx, value_cell);
        }
        plist = cdr(ctx, value_cell)?;
    }
    Ok(Word::NIL)
}

/// The classes and entries of a memo that was made for `generics` generic
/// functions, or `None` when it is out of date.
fn current_memo_entries<'memo>(
    ctx: &ThreadContext,
    memo: &'memo [Word],
    generics: usize,
) -> Result<Option<&'memo [[Word; 2]]>, ObjectError> {
    let Some((&[cell, generation, registry_key], pairs)) = memo.split_first_chunk::<MEMO_FIELDS>()
    else {
        return Ok(None);
    };
    let Some((registries, entries)) = pairs.as_chunks::<2>().0.split_at_checked(generics) else {
        return Ok(None);
    };
    if car(ctx, cell)? != generation {
        return Ok(None);
    }
    // check-added-lines: allow(index) Array pattern, not indexing.
    for [name, registry] in registries.iter().copied() {
        if plist_value(ctx, name, registry_key)? != registry {
            return Ok(None);
        }
    }
    Ok(Some(entries))
}

/// The value that `entries` have for `class`, unless it is out of date.
fn find_memo_value(
    ctx: &ThreadContext,
    entries: &[[Word; 2]],
    class: Word,
) -> Result<Option<Word>, ObjectError> {
    let Some([_, entry]) = entries.iter().find(|[known, _]| *known == class) else {
        return Ok(None);
    };
    let words = simple_vector_words(ctx, *entry)?;
    let (value, definitions) = words.split_first().ok_or(ObjectError::Layout)?;
    let current = definitions
        .as_chunks::<DEFINITION_WIDTH>()
        .0
        .iter()
        .all(|[class, known @ ..]| class_definition(ctx, *class).as_ref() == Some(known));
    Ok(current.then_some(*value))
}

/// The words of a memo without entries.
fn memo_state<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    generics: &[&str],
) -> Result<ncl_object::HandleVec<'ctx>, ObjectError> {
    let cell = class_generation_cell(scope, runtime)?;
    let registry_key = method_registry_key(scope, runtime)?;
    let generation = car(scope.context(), scope.get(cell).as_word())?;
    let mut state = root_words(scope, &[scope.get(cell).as_word(), generation]);
    dispatch_push_handle(scope, &mut state, registry_key);
    for generic in generics {
        let name = existing_or_intern(scope, runtime, COMMON_LISP, generic)?;
        let registry = method_registry(scope, runtime, name)?;
        dispatch_push_handle(scope, &mut state, name);
        dispatch_push_handle(scope, &mut state, registry);
    }
    Ok(state)
}

/// The `NCL` symbol `kind`, which the runtime keeps after the first lookup.
fn memo_key<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    kind: &'static str,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    if let Some(key) = runtime.library_word(kind) {
        return Ok(scope.root(Local::from_word(key)));
    }
    let key = scope.intern(runtime, "NCL", kind)?;
    runtime.register_library_word(kind, scope.get(key).as_word());
    Ok(key)
}

/// What `compute` derives from the definition of `class`.
///
/// The value may also depend on the class table and on the methods of
/// `generics`, which are `COMMON-LISP` names. It is kept under the `NCL` symbol
/// `kind` until one of them changes.
///
/// # Errors
/// Returns the error of `compute`, or an object error for a malformed class.
pub fn class_memo<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    kind: &'static str,
    generics: &[&str],
    class: ncl_object::Handle<'ctx>,
    compute: impl FnOnce(&mut Scope<'ctx>) -> Result<ncl_object::Handle<'ctx>, ObjectError>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let key = memo_key(scope, runtime, kind)?;
    let [key_word, class_word] = [key, class].map(|handle| scope.get(handle).as_word());
    let memo = stored_memo(scope.context(), key_word)?;
    if let Some(entries) = current_memo_entries(scope.context(), &memo, generics.len())?
        && let Some(value) = find_memo_value(scope.context(), entries, class_word)?
    {
        return Ok(scope.root(Local::from_word(value)));
    }

    // Read before the value, so that a change in between makes the entry stale.
    let mut fields = memo_state(scope, runtime, generics)?;
    let class_word = scope.get(class).as_word();
    let Some(definitions) = class_definitions(scope.context(), class_word) else {
        return compute(scope);
    };
    let definitions = root_words(scope, &definitions);
    let value = compute(scope)?;
    let mut entry = scope.root_many(&[]);
    for field in std::iter::once(value).chain(definitions.iter().copied()) {
        dispatch_push_handle(scope, &mut entry, field);
    }
    let entry = scope.make_simple_vector(runtime, &entry)?;

    let state = handle_words(scope, &fields);
    dispatch_push_handle(scope, &mut fields, class);
    dispatch_push_handle(scope, &mut fields, entry);
    let [key_word, class_word] = [key, class].map(|handle| scope.get(handle).as_word());
    let memo = stored_memo(scope.context(), key_word)?;
    if let Some(entries) = memo.strip_prefix(state.as_slice()) {
        let entries = entries.as_chunks::<2>().0;
        if entries.len() < CLASS_MEMO_LIMIT {
            // check-added-lines: allow(index) Array pattern, not indexing.
            for [known, entry] in entries.iter().copied() {
                if known != class_word {
                    fields.push(scope, Local::from_word(known));
                    fields.push(scope, Local::from_word(entry));
                }
            }
        }
    }
    let memo = scope.make_simple_vector(runtime, &fields)?;
    set_symbol_plist_property(scope, runtime, key, key, memo)?;
    Ok(value)
}

/// The memo entry of a class whose instances have to be looked at one by one.
const PER_INSTANCE: Word = Word::fixnum(0);

/// `class_memo` for a value that depends on the methods applicable to a direct
/// instance of `class`.
///
/// `initializers` are those of `generics` that take the instance as their first
/// argument. While one of their methods has an `EQL` specializer for it, the
/// instances of a class may differ, and `compute` runs for each of them. It must
/// not return the fixnum 0, which marks such a class.
///
/// # Errors
/// Returns the error of `compute`, or an object error for a malformed class or
/// registry.
pub fn instance_memo<'ctx>(
    scope: &mut Scope<'ctx>,
    runtime: &Runtime,
    kind: &'static str,
    generics: &[&str],
    initializers: &[&str],
    class: ncl_object::Handle<'ctx>,
    compute: impl Fn(&mut Scope<'ctx>) -> Result<ncl_object::Handle<'ctx>, ObjectError>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let remembered = class_memo(scope, runtime, kind, generics, class, |scope| {
        if has_method_for_one_object(scope, runtime, initializers)? {
            return Ok(scope.root(Local::from_word(PER_INSTANCE)));
        }
        compute(scope)
    })?;
    if scope.get(remembered).as_word() == PER_INSTANCE {
        return compute(scope);
    }
    Ok(remembered)
}

/// The words of the memo under `key`; none when there is no memo.
fn stored_memo(ctx: &ThreadContext, key: Word) -> Result<Vec<Word>, ObjectError> {
    match plist_value(ctx, key, key)? {
        Word::NIL => Ok(Vec::new()),
        memo => simple_vector_words(ctx, memo),
    }
}

#[cfg(test)]
#[path = "tests/class_memo_tests.rs"]
mod class_memo_tests;

#[cfg(test)]
#[path = "tests/instance_memo_tests.rs"]
mod instance_memo_tests;

#[cfg(test)]
#[path = "tests/metaobject_failure_tests.rs"]
mod metaobject_failure_tests;

#[cfg(test)]
#[path = "tests/memo_failure_tests.rs"]
mod memo_failure_tests;

#[cfg(test)]
#[path = "tests/per_instance_memo_tests.rs"]
mod per_instance_memo_tests;
