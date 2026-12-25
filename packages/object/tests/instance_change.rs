//! Changing the class and slots of an existing instance.

use ncl_object::{
    Instance, ObjectError, Runtime, ThreadContext, Word, change_instance, instance_class,
    make_instance, slot_ref,
};
use ncl_sys::StorageCondition;

#[test]
fn a_changed_instance_keeps_its_identity_and_reports_failures() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let instance = make_instance(&mut ctx, &runtime, Word::fixnum(1), &[Word::fixnum(10)])?;
    let changed = change_instance(
        &mut ctx,
        &runtime,
        instance,
        Word::fixnum(2),
        &[Word::fixnum(20)],
    );
    assert_eq!(changed, Ok(()));
    assert_eq!(instance_class(&ctx, instance), Ok(Word::fixnum(2)));
    assert_eq!(slot_ref(&ctx, instance, 0), Ok(Word::fixnum(20)));

    let not_an_object = Instance::from_word(Word::fixnum(3));
    let changed = change_instance(&mut ctx, &runtime, not_an_object, Word::NIL, &[]);
    assert!(changed.is_err(), "{changed:?}");

    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let changed = change_instance(&mut ctx, &runtime, instance, Word::NIL, &[Word::NIL]);
    assert_eq!(
        changed,
        Err(ObjectError::Storage(StorageCondition::CapacityExceeded))
    );
    Ok(())
}
