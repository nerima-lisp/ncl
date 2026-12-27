//! Pending conditions follow objects moved by collection.

use ncl_object::{HeapRootedWord, Runtime, ThreadContext, Word, car, make_cons};

#[test]
fn pending_condition_follows_a_moved_object() -> Result<(), Box<dyn std::error::Error>> {
    for full in [false, true] {
        let runtime = Runtime::new()?;
        let mut context = ThreadContext::new();
        context.register(&runtime)?;
        context
            .thread_access()
            .set_conservative_scan_for_test(false);
        context.set_strict_forwarding(true);
        let object = make_cons(&mut context, &runtime, Word::fixnum(42), Word::NIL)?;
        let root = HeapRootedWord::new(&context, object)?;
        context.set_pending_condition(object);
        let mut context = Box::new(context);
        context.collect(full)?;
        assert_ne!(root.get(), object, "collection did not move the object");
        let pending = context.take_pending_condition();
        assert_eq!(pending, Some(root.get()));
        assert_eq!(car(&context, root.get())?, Word::fixnum(42));
        assert_eq!(context.take_pending_condition(), None);
        context.set_pending_condition(Word::NIL);
        assert_eq!(context.take_pending_condition(), Some(Word::NIL));
        assert_eq!(context.take_pending_condition(), None);
    }
    Ok(())
}

#[test]
fn pending_condition_keeps_its_object_alive() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    context.register(&runtime)?;
    context
        .thread_access()
        .set_conservative_scan_for_test(false);
    let object = make_cons(&mut context, &runtime, Word::fixnum(23), Word::NIL)?;
    context.set_pending_condition(object);
    context.collect(true)?;
    let retained = context
        .take_pending_condition()
        .ok_or("missing condition")?;
    assert_ne!(retained, object, "collection did not move the object");
    assert_eq!(car(&context, retained)?, Word::fixnum(23));
    Ok(())
}

#[test]
fn pending_condition_can_be_replaced_before_registration() -> Result<(), Box<dyn std::error::Error>>
{
    let runtime = Runtime::new()?;
    let mut context = ThreadContext::new();
    assert_eq!(context.take_pending_condition(), None);
    context.set_pending_condition(Word::fixnum(7));
    context.set_pending_condition(Word::NIL);
    context.register(&runtime)?;
    context.collect(true)?;
    assert_eq!(context.take_pending_condition(), Some(Word::NIL));
    assert_eq!(context.take_pending_condition(), None);
    Ok(())
}
