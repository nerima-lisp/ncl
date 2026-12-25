/// CLHS 4.3.6: give the standard class whose proper name is `name` a new
/// definition, so that the class object, its subclasses and its instances stay
/// valid.
///
/// Returns `false`, and changes nothing, when `name` has no such class, when the
/// new superclasses inherit from it, or when the slots of its instances would
/// move: an instance does not record the layout it was made with.
///
/// # Errors
///
/// Changes nothing and returns an error when CLHS 4.3.5 finds no class
/// precedence list for the class or a subclass under the new definition.
fn redefine_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
    superclass: Word,
    slots: Word,
) -> Result<bool, ObjectError> {
    let Some(class) = redefinable_class(ctx, runtime, name)? else {
        return Ok(false);
    };
    if !mop::class_is_finalized(ctx, class)? {
        define_unfinalized_class(ctx, runtime, class, superclass, slots)?;
        return Ok(true);
    }
    for parent in direct_superclasses(ctx, superclass)? {
        if class_is_subclass(ctx, parent, class)? {
            return Ok(false);
        }
    }
    let effective = merged_slots(ctx, superclass, slots)?;
    let current = class_effective_slots(ctx, class)?;
    // Instances of `class` cannot follow the slots that a superclass gets later.
    let moves = inherits_unfinalized(ctx, superclass)?
        || instance_layout(ctx, &effective)? != instance_layout(ctx, &current)?;
    let affected = if moves {
        vec![class]
    } else {
        subclasses_after_superclasses(ctx, runtime, class)?
    };
    let previous = simple_vector_ref(ctx, class, CLASS_DIRECT_SUPERCLASS)?;
    replace_superclass(ctx, runtime, class, superclass, &affected)?;
    if moves {
        ncl_object::simple_vector_set(ctx, class, CLASS_DIRECT_SUPERCLASS, previous)?;
        return Ok(false);
    }
    keep_shared_values(ctx, &current, slots)?;
    ncl_object::simple_vector_set(ctx, class, CLASS_SLOTS, slots)?;
    for affected_class in affected {
        let superclass = simple_vector_ref(ctx, affected_class, CLASS_DIRECT_SUPERCLASS)?;
        let slots = simple_vector_ref(ctx, affected_class, CLASS_SLOTS)?;
        let stored = simple_vector_ref(ctx, affected_class, CLASS_EFFECTIVE_SLOTS)?;
        for (index, slot) in merged_slots(ctx, superclass, slots)?.into_iter().enumerate() {
            ncl_object::simple_vector_set(ctx, stored, index, slot)?;
        }
    }
    Ok(true)
}

/// The class that `name` names and that is itself named `name`, when it is a
/// standard class or waits for its definition.
fn redefinable_class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: Word,
) -> Result<Option<Word>, ObjectError> {
    let Some(class) = lookup_class_designator(ctx, runtime, name)? else {
        return Ok(None);
    };
    let redefinable = simple_vector_length(ctx, class)? > CLASS_DEFAULT_INITARGS
        && [Word::NIL, mop::FORWARD_REFERENCED_KIND]
            .contains(&simple_vector_ref(ctx, class, CLASS_KIND)?)
        && simple_vector_ref(ctx, class, CLASS_PROPER_NAME)? == name;
    Ok(redefinable.then_some(class))
}

fn vector_words(ctx: &ThreadContext, vector: Word) -> Result<Vec<Word>, ObjectError> {
    if vector == Word::NIL {
        return Ok(Vec::new());
    }
    (0..simple_vector_length(ctx, vector)?)
        .map(|index| simple_vector_ref(ctx, vector, index))
        .collect()
}

/// The effective slots that `make_class` gives a class with these direct
/// superclasses and direct slots, in the same order.
fn merged_slots(
    ctx: &ThreadContext,
    superclass: Word,
    slots: Word,
) -> Result<Vec<Word>, ObjectError> {
    let mut merged: Vec<(Word, Word)> = Vec::new();
    for parent in direct_superclasses(ctx, superclass)? {
        for slot in class_effective_slots(ctx, parent)? {
            let key = slot_key(ctx, slot)?;
            if !merged.iter().any(|(known, _)| *known == key) {
                merged.push((key, slot));
            }
        }
    }
    for slot in vector_words(ctx, slots)? {
        let key = slot_key(ctx, slot)?;
        match merged.iter_mut().find(|(known, _)| *known == key) {
            Some((_, inherited)) => *inherited = slot,
            None => merged.push((key, slot)),
        }
    }
    Ok(merged.into_iter().map(|(_, slot)| slot).collect())
}

/// The cell of a class-allocated slot descriptor.
fn descriptor_cell(ctx: &ThreadContext, slot: Word) -> Option<Word> {
    simple_vector_ref(ctx, slot, 3).ok()
}

/// What decides where an instance keeps each slot: its name, and whether the
/// class holds it instead.
fn instance_layout(
    ctx: &ThreadContext,
    slots: &[Word],
) -> Result<Vec<(Word, bool)>, ObjectError> {
    slots
        .iter()
        .map(|slot| Ok((slot_key(ctx, *slot)?, descriptor_cell(ctx, *slot).is_some())))
        .collect()
}

/// Give `class` its new direct superclasses, unless one of the `affected`
/// classes then loses its class precedence list. A class that its own name no
/// longer finds does not count: a later definition has replaced it.
fn replace_superclass(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
    superclass: Word,
    affected: &[Word],
) -> Result<(), ObjectError> {
    let mut ordered = Vec::new();
    for candidate in affected.iter().copied() {
        let name = simple_vector_ref(ctx, candidate, CLASS_PROPER_NAME)?;
        if redefinable_class(ctx, runtime, name) == Ok(Some(candidate))
            && mop::class_precedence_order(ctx, candidate).is_ok()
        {
            ordered.push(candidate);
        }
    }
    let previous = simple_vector_ref(ctx, class, CLASS_DIRECT_SUPERCLASS)?;
    ncl_object::simple_vector_set(ctx, class, CLASS_DIRECT_SUPERCLASS, superclass)?;
    if ordered
        .into_iter()
        .all(|ordered_class| mop::class_precedence_order(ctx, ordered_class).is_ok())
    {
        return Ok(());
    }
    ncl_object::simple_vector_set(ctx, class, CLASS_DIRECT_SUPERCLASS, previous)?;
    Err(ObjectError::TypeError)
}

/// CLHS 4.3.6: a slot that is shared before and after the redefinition keeps its
/// value, also when the class inherited the slot before. The value is copied,
/// because the superclass goes on using its own cell.
fn keep_shared_values(
    ctx: &mut ThreadContext,
    current: &[Word],
    slots: Word,
) -> Result<(), ObjectError> {
    for slot in vector_words(ctx, slots)? {
        let key = slot_key(ctx, slot)?;
        for old_slot in current.iter().copied() {
            if slot_key(ctx, old_slot)? == key
                && let Some(cell) = descriptor_cell(ctx, slot)
                && let Some(old_cell) = descriptor_cell(ctx, old_slot)
            {
                let value = ncl_object::car(ctx, old_cell)?;
                ncl_object::rplaca(ctx, cell, value)?;
            }
        }
    }
    Ok(())
}

/// `class` and every class that inherits from it, each after its superclasses.
fn subclasses_after_superclasses(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    class: Word,
) -> Result<Vec<Word>, ObjectError> {
    let mut found = Vec::new();
    for identity in 0..NEXT_CLASS_IDENTITY.load(std::sync::atomic::Ordering::Relaxed) {
        let key = class_identity_key(Word::fixnum(identity))?;
        if let Some(candidate) = runtime.class(ctx, &key)
            && class_is_subclass(ctx, candidate, class)?
        {
            found.push(candidate);
        }
    }
    // A class has every superclass of its superclasses, and itself besides.
    let mut ranked = Vec::with_capacity(found.len());
    for candidate in found.iter().copied() {
        let mut rank = 0_usize;
        for other in found.iter().copied() {
            rank += usize::from(class_is_subclass(ctx, candidate, other)?);
        }
        ranked.push((rank, candidate));
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    Ok(ranked.into_iter().map(|(_, candidate)| candidate).collect())
}

#[cfg(test)]
#[path = "tests/class_redefinition_tests.rs"]
mod class_redefinition_tests;
