use super::*;
use crate::fresh_symbol;
use ncl_object::{Runtime, ThreadContext};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

static PLACE_EXPANSIONS: AtomicUsize = AtomicUsize::new(0);
static PLACE_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn typed_setf_expansion_propagates_allocation_failures() -> Result<(), ObjectError> {
    for parallel in [false, true] {
        let mut failures = 0;
        let mut completed = false;
        for count in 0..256 {
            let runtime = Runtime::new()?;
            let mut ctx = ThreadContext::new();
            ctx.register(&runtime)?;
            let registry = PlaceRegistry::new(&runtime);
            let the = symbol(&mut ctx, &runtime, "THE")?;
            let ty = symbol(&mut ctx, &runtime, "FIXNUM")?;
            let variable = symbol(&mut ctx, &runtime, "TEST-PLACE-VARIABLE")?;
            let place = list(&mut ctx, &runtime, &[the, ty, variable])?;
            let inputs = [place, Word::fixnum(4)];
            let success = ncl_object::with_rooted_slice(&mut ctx, &inputs, |ctx, roots| {
                ctx.thread_access()
                    .set_fail_allocation_after_for_test(count)?;
                let result = if parallel {
                    expand_psetf(ctx, &runtime, &registry, roots)
                } else {
                    expand_setf(ctx, &runtime, &registry, roots)
                };
                ctx.thread_access()
                    .set_fail_allocation_after_for_test(usize::MAX)?;
                match result {
                    Err(ObjectError::Storage(ncl_object::StorageCondition::CapacityExceeded)) => {
                        Ok(false)
                    }
                    Ok(expansion) => {
                        assert!(expansion.is_cons());
                        Ok(true)
                    }
                    Err(error) => Err(error),
                }
            })?;
            if success {
                completed = true;
                break;
            }
            failures += 1;
        }
        assert!(
            completed && failures > 0,
            "parallel={parallel}: {failures} failures"
        );
    }
    Ok(())
}

fn place_expander(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    PLACE_EXPANSIONS.fetch_add(1, Ordering::Relaxed);
    ncl_object::with_roots(ctx, arguments, |ctx, arguments| {
        let value = arguments.first().ok_or(ObjectError::TypeError)?.get();
        let temporary = fresh_symbol(ctx, runtime)?;
        let temporary = ncl_object::HeapRootedWord::new(ctx, temporary)?;
        let store = fresh_symbol(ctx, runtime)?;
        let store = ncl_object::HeapRootedWord::new(ctx, store)?;
        let set = symbol(ctx, runtime, "SET")?;
        let set = ncl_object::HeapRootedWord::new(ctx, set)?;
        let store_form = list(ctx, runtime, &[set.get(), store.get(), temporary.get()])?;
        let store_form = ncl_object::HeapRootedWord::new(ctx, store_form)?;
        Ok(SetfExpansion {
            temporary_variables: vec![temporary.get()],
            value_forms: vec![value],
            store_variables: vec![store.get()],
            store_form: store_form.get(),
            access_form: temporary.get(),
        })
    })
}

fn invalid_place_expander(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    arguments: &[Word],
) -> Result<SetfExpansion, ObjectError> {
    let value = arguments.first().copied().ok_or(ObjectError::TypeError)?;
    Ok(SetfExpansion {
        temporary_variables: Vec::new(),
        value_forms: vec![value],
        store_variables: vec![Word::NIL],
        store_form: Word::NIL,
        access_form: value,
    })
}

fn place_form(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    operator: Word,
    value: Word,
) -> Result<Word, ObjectError> {
    list(ctx, runtime, &[operator, value])
}

#[test]
fn place_subforms_are_expanded_once_per_place() -> Result<(), ObjectError> {
    let _guard = PLACE_TEST_LOCK.lock().map_err(|_| ObjectError::TypeError)?;
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let operator = symbol(&mut ctx, &runtime, "TEST-PLACE")?;
    let side_effect = symbol(&mut ctx, &runtime, "SIDE-EFFECT")?;
    let registry = PlaceRegistry::new(&runtime);
    registry.define(&ctx, operator, place_expander)?;
    let first = place_form(&mut ctx, &runtime, operator, side_effect)?;
    let second = place_form(&mut ctx, &runtime, operator, side_effect)?;

    PLACE_EXPANSIONS.store(0, Ordering::Relaxed);
    expand_psetf(&mut ctx, &runtime, &registry, &[first, Word::fixnum(1)])?;
    assert_eq!(PLACE_EXPANSIONS.load(Ordering::Relaxed), 1);

    PLACE_EXPANSIONS.store(0, Ordering::Relaxed);
    expand_shiftf(
        &mut ctx,
        &runtime,
        &registry,
        &[first, second, Word::fixnum(1)],
    )?;
    assert_eq!(PLACE_EXPANSIONS.load(Ordering::Relaxed), 2);

    PLACE_EXPANSIONS.store(0, Ordering::Relaxed);
    expand_rotatef(&mut ctx, &runtime, &registry, &[first, second])?;
    assert_eq!(PLACE_EXPANSIONS.load(Ordering::Relaxed), 2);

    for expand in [
        expand_incf
            as fn(
                &mut ThreadContext,
                &Runtime,
                &PlaceRegistry,
                &[Word],
            ) -> Result<Word, ObjectError>,
        expand_decf,
    ] {
        PLACE_EXPANSIONS.store(0, Ordering::Relaxed);
        expand(&mut ctx, &runtime, &registry, &[first])?;
        assert_eq!(PLACE_EXPANSIONS.load(Ordering::Relaxed), 1);
    }

    for new_only in [false, true] {
        PLACE_EXPANSIONS.store(0, Ordering::Relaxed);
        expand_push(
            &mut ctx,
            &runtime,
            &registry,
            &[Word::fixnum(1), first],
            new_only,
        )?;
        assert_eq!(PLACE_EXPANSIONS.load(Ordering::Relaxed), 1);
    }

    PLACE_EXPANSIONS.store(0, Ordering::Relaxed);
    expand_pop(&mut ctx, &runtime, &registry, &[first])?;
    assert_eq!(PLACE_EXPANSIONS.load(Ordering::Relaxed), 1);
    Ok(())
}

#[test]
fn psetf_keeps_each_place_and_value_in_source_order() -> Result<(), ObjectError> {
    let _guard = PLACE_TEST_LOCK.lock().map_err(|_| ObjectError::TypeError)?;
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let operator = symbol(&mut ctx, &runtime, "ORDERED-PLACE")?;
    let registry = PlaceRegistry::new(&runtime);
    registry.define(&ctx, operator, place_expander)?;
    let first = place_form(&mut ctx, &runtime, operator, Word::fixnum(11))?;
    let second = place_form(&mut ctx, &runtime, operator, Word::fixnum(22))?;

    let expansion = expand_psetf(
        &mut ctx,
        &runtime,
        &registry,
        &[first, Word::fixnum(1), second, Word::fixnum(2)],
    )?;
    let outer = elements(&mut ctx, expansion)?;
    assert_eq!(outer.len(), 3);
    assert_eq!(outer[0], symbol(&mut ctx, &runtime, "LET*")?);
    let bindings = elements(&mut ctx, outer[1])?;
    assert_eq!(bindings.len(), 4);
    assert_eq!(elements(&mut ctx, bindings[0])?[1], Word::fixnum(11));
    assert_eq!(elements(&mut ctx, bindings[1])?[1], Word::fixnum(1));
    assert_eq!(elements(&mut ctx, bindings[2])?[1], Word::fixnum(22));
    assert_eq!(elements(&mut ctx, bindings[3])?[1], Word::fixnum(2));
    assert_eq!(
        elements(&mut ctx, outer[2])?.last().copied(),
        Some(Word::NIL)
    );
    Ok(())
}

#[test]
fn setf_forms_validate_pairs_and_empty_psetf_expands_to_progn() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let registry = PlaceRegistry::new(&runtime);

    assert!(matches!(
        expand_setf(&mut ctx, &runtime, &registry, &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        expand_psetf(&mut ctx, &runtime, &registry, &[Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    ));

    let expansion = expand_psetf(&mut ctx, &runtime, &registry, &[])?;
    let parts = elements(&mut ctx, expansion)?;
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "PROGN")?);
    assert_eq!(parts[1], Word::NIL);
    Ok(())
}

#[test]
fn place_value_preserves_the_type_chain_and_rejects_malformed_the() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let the = symbol(&mut ctx, &runtime, "THE")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let variable = symbol(&mut ctx, &runtime, "VALUE")?;
    let inner = list(&mut ctx, &runtime, &[the, integer, variable])?;
    let place = list(&mut ctx, &runtime, &[the, fixnum, inner])?;
    let replacement = symbol(&mut ctx, &runtime, "REPLACEMENT")?;

    let value = super::place_value(&mut ctx, &runtime, place, replacement)?;
    let outer_parts = elements(&mut ctx, value)?;
    assert_eq!(outer_parts.len(), 3);
    assert_eq!(outer_parts[0], the);
    assert_eq!(outer_parts[1], integer);
    let inner_parts = elements(&mut ctx, outer_parts[2])?;
    assert_eq!(inner_parts, vec![the, fixnum, replacement]);

    let malformed = list(&mut ctx, &runtime, &[the, fixnum])?;
    assert!(matches!(
        super::place_value(&mut ctx, &runtime, malformed, replacement),
        Err(ObjectError::TypeError)
    ));

    let registry = PlaceRegistry::new(&runtime);
    assert!(matches!(
        expand_get_setf_expansion(&mut ctx, &runtime, &registry, Word::fixnum(1)),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn place_rejects_a_foreign_registry_malformed_the_and_invalid_expansion() -> Result<(), ObjectError>
{
    let runtime = Runtime::new()?;
    let other_runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let registry = PlaceRegistry::new(&runtime);
    let value = symbol(&mut ctx, &runtime, "PLACE-VALUE")?;

    assert!(matches!(
        expand_get_setf_expansion(
            &mut ctx,
            &runtime,
            &PlaceRegistry::new(&other_runtime),
            value,
        ),
        Err(ObjectError::TypeError)
    ));

    let the = symbol(&mut ctx, &runtime, "THE")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let malformed_the = list(&mut ctx, &runtime, &[the, fixnum, value, Word::NIL])?;
    assert!(matches!(
        expand_get_setf_expansion(&mut ctx, &runtime, &registry, malformed_the),
        Err(ObjectError::TypeError)
    ));

    let operator = symbol(&mut ctx, &runtime, "INVALID-PLACE-EXPANSION")?;
    registry.define(&ctx, operator, invalid_place_expander)?;
    let invalid_place = place_form(&mut ctx, &runtime, operator, value)?;
    assert!(matches!(
        expand_get_setf_expansion(&mut ctx, &runtime, &registry, invalid_place),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn setf_construction_survives_moving_gc_between_places() -> Result<(), ObjectError> {
    let _guard = PLACE_TEST_LOCK.lock().map_err(|_| ObjectError::TypeError)?;
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    let operator = symbol(&mut ctx, &runtime, "MOVING-PLACE")?;
    let registry = PlaceRegistry::new(&runtime);
    registry.define(&ctx, operator, place_expander)?;
    let first = place_form(&mut ctx, &runtime, operator, Word::fixnum(11))?;
    let second = place_form(&mut ctx, &runtime, operator, Word::fixnum(22))?;
    ctx.set_gc_stress(true);

    ncl_object::with_heap_rooted_slice(&mut ctx, &[first, second], |ctx, places| {
        let form = expand_setf(
            ctx,
            &runtime,
            &registry,
            &[
                places.first().ok_or(ObjectError::TypeError)?.get(),
                Word::fixnum(1),
                places.get(1).ok_or(ObjectError::TypeError)?.get(),
                Word::fixnum(2),
            ],
        )?;
        let form = ncl_object::HeapRootedWord::new(ctx, form)?;
        ctx.collect(true)?;
        assert!(!elements(ctx, form.get())?.is_empty());

        let form = expand_psetf(
            ctx,
            &runtime,
            &registry,
            &[
                places.first().ok_or(ObjectError::TypeError)?.get(),
                Word::fixnum(3),
                places.get(1).ok_or(ObjectError::TypeError)?.get(),
                Word::fixnum(4),
            ],
        )?;
        let form = ncl_object::HeapRootedWord::new(ctx, form)?;
        ctx.collect(true)?;
        assert!(!elements(ctx, form.get())?.is_empty());
        Ok(())
    })
}
