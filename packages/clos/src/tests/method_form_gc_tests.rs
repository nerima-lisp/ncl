//! Expanding a method for `CALL-METHOD` interns a new alias symbol.

use super::*;
use ncl_object::HeapRootedWord;

#[path = "method_form_failure_tests.rs"]
mod method_form_failure_tests;

#[test]
fn method_form_installs_the_current_method_function() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    crate::register(&runtime, &mut ctx)?;
    let closure = ncl_object::make_closure(
        &mut ctx,
        &runtime,
        0,
        Word::NIL,
        Word::NIL,
        ncl_object::CodeObject::from_word(Word::NIL),
        &[],
    )?;
    let closure = HeapRootedWord::new(&ctx, closure.as_word())?;
    let method = HeapRootedWord::new(&ctx, Word::NIL)?;
    // `(qualifiers specializers function)`, consed from the back.
    for index in 0..3 {
        let element = if index == 0 { closure.get() } else { Word::NIL };
        method.set(ncl_object::make_cons(
            &mut ctx,
            &runtime,
            element,
            method.get(),
        )?);
    }
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let form = {
        let mut scope = Scope::new(&mut ctx);
        let handle = scope.root(Local::from_word(method.get()));
        let form = expand_method_form(&mut scope, &runtime, handle)?;
        scope.get(form).as_word()
    };
    ctx.set_gc_stress(false);

    // (function NAME)
    let name = ncl_object::car(&ctx, ncl_object::cdr(&ctx, form)?)?;
    assert_eq!(ncl_object::symbol_function(&ctx, name)?, closure.get());
    Ok(())
}
