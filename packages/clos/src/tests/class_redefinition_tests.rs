use super::*;
use crate::register;

#[test]
fn a_malformed_redefinition_leaves_the_class_unchanged() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "MALFORMED-REDEFINITION")?;
    let name = scope.get(name).as_word();
    drop(scope);
    let class = make_class(&mut ctx, &runtime, name, Word::NIL, Word::NIL, Word::NIL)?;
    runtime.define_class(&mut ctx, "MALFORMED-REDEFINITION".to_owned(), class)?;
    let improper = ncl_object::make_cons(&mut ctx, &runtime, class, Word::fixnum(1))?;
    let before = vector_words(&ctx, class)?;
    let definitions = [
        (improper, Word::NIL),
        (Word::fixnum(1), Word::NIL),
        (Word::NIL, Word::fixnum(1)),
    ];
    for (superclass, slots) in definitions {
        assert!(redefine_class(&mut ctx, &runtime, name, superclass, slots).is_err());
        assert_eq!(vector_words(&ctx, class)?, before);
    }
    assert_eq!(
        redefine_class(&mut ctx, &runtime, name, Word::NIL, Word::NIL),
        Ok(true)
    );
    assert_eq!(vector_words(&ctx, class)?, before);
    Ok(())
}

#[test]
fn a_class_definition_needs_a_name_superclasses_and_well_formed_slots() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "INCOMPLETE-DEFINITION")?;
    let unnamed = scope.root_many(&[Local::from_word(Word::fixnum(1))]);
    let unnamed = scope.make_list(&runtime, &unnamed)?;
    let words = [
        scope.get(name).as_word(),
        Word::NIL,
        scope.get(unnamed).as_word(),
    ];
    drop(scope);
    let mut define = |supplied: &[Word]| {
        define_class_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(supplied),
            &mut MultipleValues::new(),
        )
    };
    for count in 0..=words.len() {
        let supplied = words.get(..count).ok_or(ObjectError::Layout)?;
        assert!(define(supplied).is_err(), "{count} arguments");
    }
    let [name, _, slots] = words;
    assert!(define(&[name, Word::fixnum(1), Word::NIL]).is_err());
    assert!(define(&[name, Word::NIL, Word::fixnum(1)]).is_err());
    assert!(define(&[name, slots, Word::NIL]).is_err());
    assert_eq!(runtime.class(&mut ctx, "INCOMPLETE-DEFINITION"), None);
    Ok(())
}
