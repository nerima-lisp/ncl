use super::*;
use crate::form::elements;

/// Defaults `((FIRST SECOND) supplied)`, or the same without the supplied
/// default, while every part is young and each allocation collects. The result
/// must be `((FIRST SECOND) default)` with the current address of every part.
fn check_defaulting(has_default: bool, is_key: bool) -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    ctx.set_strict_forwarding(true);
    let mut roots = HeapRootedWords::default();
    for name in ["FIRST-NAME", "SECOND-NAME", "DEFAULT-FORM"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let [first, second, default_form] = roots.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    let name = list(&mut ctx, &runtime, &[first.get(), second.get()])?;
    let mut default = list(&mut ctx, &runtime, &[default_form.get()])?;
    let (parameter, mut star) = if has_default {
        let parameter = list(&mut ctx, &runtime, &[name, default])?;
        (parameter, Word::NIL)
    } else {
        (list(&mut ctx, &runtime, &[name])?, default)
    };
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let result = ncl_object::with_root(&mut ctx, &mut default, |ctx, _| {
        ncl_object::with_root(ctx, &mut star, |ctx, star| {
            defaulted_parameter(ctx, &runtime, parameter, star, is_key)
        })
    })?;
    ctx.set_gc_stress(false);

    let parts = elements(&mut ctx, result)?;
    assert_eq!(parts.len(), 2);
    assert_eq!(elements(&mut ctx, parts[0])?, [first.get(), second.get()]);
    assert_eq!(parts[1], default);
    Ok(())
}

#[test]
fn a_destructured_parameter_keeps_its_supplied_default() -> Result<(), ObjectError> {
    check_defaulting(true, false)
}

#[test]
fn a_destructured_parameter_without_a_default_gets_the_current_star() -> Result<(), ObjectError> {
    check_defaulting(false, false)
}

#[test]
fn a_key_parameter_keeps_its_keyword_and_variable_pair() -> Result<(), ObjectError> {
    check_defaulting(true, true)?;
    check_defaulting(false, true)
}
