use super::*;
use crate::register;

type SlotBuiltin = fn(
    &mut ThreadContext,
    &Runtime,
    &BuiltinArgs<'_>,
    &mut MultipleValues,
) -> Result<Word, ObjectError>;

#[test]
fn slot_functions_reject_missing_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let class = make_class(
        &mut ctx,
        &runtime,
        Word::NIL,
        Word::NIL,
        Word::NIL,
        Word::NIL,
    )?;
    let instance = allocate_instance(&mut ctx, &runtime, class, &[])?.as_word();
    let builtins: [(SlotBuiltin, usize); 5] = [
        (slot_value_builtin, 2),
        (slot_set_builtin, 3),
        (slot_boundp_builtin, 2),
        (slot_makunbound_builtin, 2),
        (set_initfunction_builtin, 2),
    ];
    for (position, (builtin, required)) in builtins.into_iter().enumerate() {
        let first = if position == 4 { class } else { instance };
        let words = [first, Word::fixnum(0), Word::NIL];
        for count in 0..required {
            let supplied = words.get(..count).ok_or(ObjectError::Layout)?;
            let result = builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(supplied),
                &mut MultipleValues::new(),
            );
            assert!(result.is_err(), "builtin {position}, {count} arguments");
        }
    }
    Ok(())
}

#[test]
fn an_initfunction_needs_a_slot_of_the_class() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let name = Word::fixnum(1);
    let descriptor =
        ncl_object::make_simple_vector(&mut ctx, &runtime, &[name, Word::NIL, Word::NIL])?;
    let slots = ncl_object::make_simple_vector(&mut ctx, &runtime, &[descriptor])?;
    let class = make_class(&mut ctx, &runtime, Word::NIL, Word::NIL, slots, Word::NIL)?;
    let mut install = |slot: Word, supplied: usize| {
        let words = [class, slot, Word::fixnum(7)];
        set_initfunction_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(words.get(..supplied).ok_or(ObjectError::Layout)?),
            &mut MultipleValues::new(),
        )
    };
    assert_eq!(install(Word::fixnum(2), 3), Err(ObjectError::TypeError));
    assert!(install(name, 2).is_err());
    assert_eq!(install(name, 3), Ok(Word::NIL));
    assert_eq!(simple_vector_ref(&ctx, descriptor, 2)?, Word::fixnum(7));
    Ok(())
}
