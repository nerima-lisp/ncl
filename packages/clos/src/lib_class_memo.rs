/// A full memo starts again, which bounds the search of a class that misses.
const CLASS_MEMO_LIMIT: usize = 64;

// Fields of a memo. It is valid while the class generation and the method
// registries after its entries are the ones it was made with.
const MEMO_ENTRIES: usize = 0;
const MEMO_STATE: usize = 1;

// Fields of a memo entry. It is valid while the classes after its value, which
// are the class precedence list, have the definitions that follow each of them.
const MEMO_CLASS: usize = 0;
const MEMO_VALUE: usize = 1;
const MEMO_DEFINITIONS: usize = 2;

/// The class fields that a memo entry keeps for each class.
const DEFINITION_FIELDS: [usize; 3] = [CLASS_DIRECT_SUPERCLASS, CLASS_SLOTS, CLASS_EFFECTIVE_SLOTS];

/// Each class of the precedence list of `class` and its `DEFINITION_FIELDS`, or
/// `None` when `class` has no such list or one of them is not a complete class
/// descriptor.
fn class_definitions(ctx: &ThreadContext, class: Word) -> Result<Option<Vec<Word>>, ObjectError> {
    let Ok(precedence) = mop::class_precedence_order(ctx, class) else {
        return Ok(None);
    };
    let mut words = Vec::new();
    for ancestor in precedence {
        if !matches!(classify_object(ctx, ancestor), ObjectRef::SimpleVector(_))
            || simple_vector_length(ctx, ancestor)? <= CLASS_DEFAULT_INITARGS
        {
            return Ok(None);
        }
        words.push(ancestor);
        for field in DEFINITION_FIELDS {
            words.push(simple_vector_ref(ctx, ancestor, field)?);
        }
    }
    Ok(Some(words))
}

fn memo_entry_is_current(ctx: &ThreadContext, entry: Word) -> Result<bool, ObjectError> {
    let end = simple_vector_length(ctx, entry)?;
    for start in (MEMO_DEFINITIONS..end).step_by(DEFINITION_FIELDS.len() + 1) {
        let class = simple_vector_ref(ctx, entry, start)?;
        for (offset, field) in DEFINITION_FIELDS.into_iter().enumerate() {
            let known = simple_vector_ref(ctx, entry, start + 1 + offset)?;
            if simple_vector_ref(ctx, class, field)? != known {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The entries of `memo`, or `NIL` when it was made with another `state`.
fn current_memo_entries(
    ctx: &ThreadContext,
    memo: Word,
    state: &[Word],
) -> Result<Word, ObjectError> {
    for (index, word) in state.iter().enumerate() {
        if simple_vector_ref(ctx, memo, MEMO_STATE + index)? != *word {
            return Ok(Word::NIL);
        }
    }
    simple_vector_ref(ctx, memo, MEMO_ENTRIES)
}

/// The value of the newest of `entries` for `class`, unless it is out of date.
fn find_memo_value(
    ctx: &ThreadContext,
    entries: &[Word],
    class: Word,
) -> Result<Option<Word>, ObjectError> {
    for entry in entries.iter().copied() {
        if simple_vector_ref(ctx, entry, MEMO_CLASS)? == class {
            return if memo_entry_is_current(ctx, entry)? {
                simple_vector_ref(ctx, entry, MEMO_VALUE).map(Some)
            } else {
                Ok(None)
            };
        }
    }
    Ok(None)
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
    kind: &str,
    generics: &[&str],
    class: ncl_object::Handle<'ctx>,
    compute: impl FnOnce(&mut Scope<'ctx>) -> Result<ncl_object::Handle<'ctx>, ObjectError>,
) -> Result<ncl_object::Handle<'ctx>, ObjectError> {
    let key = scope.intern(runtime, "NCL", kind)?;
    let cell = class_generation_cell(scope, runtime)?;
    let generation = car(scope.context(), scope.get(cell).as_word())?;
    let mut state = root_words(scope, &[generation]);
    for generic in generics {
        let name = scope.intern(runtime, COMMON_LISP, generic)?;
        let registry = method_registry(scope, runtime, name)?;
        dispatch_push_handle(scope, &mut state, registry);
    }
    let entries = match symbol_plist_property(scope, key, key)? {
        Some(memo) => {
            let memo = scope.get(memo).as_word();
            current_memo_entries(scope.context(), memo, &handle_words(scope, &state))?
        }
        None => Word::NIL,
    };
    let known = form_elements(scope.context(), entries)?;
    let class_word = scope.get(class).as_word();
    if let Some(value) = find_memo_value(scope.context(), &known, class_word)? {
        return Ok(scope.root(Local::from_word(value)));
    }
    let full = known.len() >= CLASS_MEMO_LIMIT;
    let entries = scope.root(Local::from_word(if full { Word::NIL } else { entries }));

    // Read before the value, so that a change in between makes the entry stale.
    let Some(definitions) = class_definitions(scope.context(), class_word)? else {
        return compute(scope);
    };
    let definitions = root_words(scope, &definitions);
    let value = compute(scope)?;
    let mut fields = scope.root_many(&[]);
    for field in std::iter::once(class)
        .chain(std::iter::once(value))
        .chain(definitions.iter().copied())
    {
        dispatch_push_handle(scope, &mut fields, field);
    }
    let entry = scope.make_simple_vector(runtime, &fields)?;
    let entries = scope.make_cons(runtime, entry, entries)?;
    let mut fields = scope.root_many(&[]);
    for field in std::iter::once(entries).chain(state.iter().copied()) {
        dispatch_push_handle(scope, &mut fields, field);
    }
    let memo = scope.make_simple_vector(runtime, &fields)?;
    set_symbol_plist_property(scope, runtime, key, key, memo)?;
    Ok(value)
}

#[cfg(test)]
#[path = "tests/class_memo_tests.rs"]
mod class_memo_tests;

#[cfg(test)]
#[path = "tests/metaobject_failure_tests.rs"]
mod metaobject_failure_tests;
