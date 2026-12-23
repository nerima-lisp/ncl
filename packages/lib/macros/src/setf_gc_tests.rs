use super::*;
use ncl_object::{Runtime, ThreadContext};

/// Collects before every allocation with the conservative stack scan off, so an
/// unrooted temporary is moved or reclaimed whatever the native stack holds.
fn expand_under_precise_gc(accessor: &str, arguments: &[&str]) -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    crate::register(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    let registry = PlaceRegistry::new(&runtime);
    let mut words = ncl_object::HeapRootedWords::default();
    for name in std::iter::once(&accessor).chain(arguments) {
        let word = symbol(&mut ctx, &runtime, name)?;
        words.push(&ctx, word)?;
    }
    let words = words.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let place_form = list(&mut ctx, &runtime, &words)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let expansion = expand_get_setf_expansion(&mut ctx, &runtime, &registry, place_form)?;
    ctx.set_gc_stress(false);

    let temporaries = expansion.temporary_variables;
    assert_eq!(temporaries.len(), arguments.len());
    for (index, temporary) in temporaries.iter().enumerate() {
        ncl_object::symbol_name(&ctx, *temporary)?;
        assert!(
            !temporaries
                .iter()
                .skip(index + 1)
                .any(|other| other == temporary)
        );
    }
    let access_form = elements(&mut ctx, expansion.access_form)?;
    assert_eq!(access_form.get(1..), Some(temporaries.as_slice()));
    let store_form = elements(&mut ctx, expansion.store_form)?;
    assert_eq!(
        store_form.get(1..=temporaries.len()),
        Some(temporaries.as_slice())
    );
    Ok(())
}

#[test]
fn get_place_temporaries_stay_rooted_while_they_are_created() -> Result<(), ObjectError> {
    expand_under_precise_gc("GET", &["CAR", "CDR"])
}

#[test]
fn definition_place_temporaries_stay_current_across_allocations() -> Result<(), ObjectError> {
    expand_under_precise_gc("FDEFINITION", &["CAR"])
}

/// Whether `form` is, or contains in car or cdr position, `wanted`.
fn mentions(ctx: &ThreadContext, form: Word, wanted: Word) -> Result<bool, ObjectError> {
    Ok(form == wanted
        || (form.is_cons()
            && (mentions(ctx, ncl_object::car(ctx, form)?, wanted)?
                || mentions(ctx, ncl_object::cdr(ctx, form)?, wanted)?)))
}

#[test]
fn pushnew_keeps_its_temporaries_current_across_allocations() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    crate::register(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    let registry = PlaceRegistry::new(&runtime);
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in ["PUSH-ITEM", "PUSH-PLACE", "KEYWORD::KEY", "PUSH-KEY"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let arguments = roots.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let expansion = expand_push(&mut ctx, &runtime, &registry, &arguments, true)?;
    ctx.set_gc_stress(false);

    let parts = elements(&mut ctx, expansion)?;
    let bindings = elements(&mut ctx, parts[1])?;
    assert_eq!(bindings.len(), 2);
    for binding in bindings {
        let variable = elements(&mut ctx, binding)?[0];
        ncl_object::symbol_name(&ctx, variable)?;
        assert!(mentions(&ctx, parts[2], variable)?);
    }
    Ok(())
}

#[test]
fn setf_of_the_keeps_its_store_variable_current() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    crate::register(&runtime)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ctx.set_strict_forwarding(true);
    let registry = PlaceRegistry::new(&runtime);
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in ["THE", "INTEGER", "PLACE-VARIABLE"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let words = roots.iter().map(HeapRootedWord::get).collect::<Vec<_>>();
    let place_form = list(&mut ctx, &runtime, &words)?;
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let expansion = expand_get_setf_expansion(&mut ctx, &runtime, &registry, place_form)?;
    ctx.set_gc_stress(false);

    let store = *expansion
        .store_variables
        .first()
        .ok_or(ObjectError::TypeError)?;
    ncl_object::symbol_name(&ctx, store)?;
    assert!(mentions(&ctx, expansion.store_form, store)?);
    Ok(())
}
