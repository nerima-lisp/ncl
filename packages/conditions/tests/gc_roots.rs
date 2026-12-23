//! Regression for slot values held across the condition class lookup.

use ncl_conditions::{
    ConditionError, ConditionIdentifier, ConditionSlotValue, make_typed_condition,
};
use ncl_object::{
    HeapRootedWord, Instance, Runtime, ThreadContext, make_string, slot_ref, string_length,
};

#[test]
fn typed_condition_slots_stay_current_while_the_class_is_found() -> Result<(), ConditionError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_conditions::register(&runtime)?;
    let datum = make_string(&mut ctx, &runtime, &['a', 'b', 'c'])?;
    let datum = HeapRootedWord::new(&ctx, datum)?;
    let expected = make_string(&mut ctx, &runtime, &['d'])?;
    let expected = HeapRootedWord::new(&ctx, expected)?;

    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let condition = make_typed_condition(
        &mut ctx,
        &runtime,
        ConditionIdentifier::TypeError,
        &[
            ConditionSlotValue::from_word(datum.get()),
            ConditionSlotValue::from_word(expected.get()),
        ],
    );
    ctx.set_gc_stress(false);

    let condition = Instance::from_word(condition?.as_word());
    let stored = slot_ref(&ctx, condition, 0)?;
    assert_eq!(stored, datum.get());
    assert_eq!(string_length(&ctx, stored)?, 3);
    Ok(())
}
