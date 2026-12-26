//! Looking up a slot in something that is not a condition class is an error.

use ncl_conditions::ConditionClass;
use ncl_object::{ObjectError, Runtime, ThreadContext, Word};

#[test]
fn a_word_that_is_not_a_class_descriptor_has_no_slot_positions() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;

    let position = ConditionClass::from_word(Word::fixnum(1)).slot_position(&ctx, Word::NIL);

    assert_eq!(position, Err(ObjectError::TypeError));
    Ok(())
}
