use super::*;
use crate::register;

#[test]
fn a_malformed_redefinition_leaves_the_class_unchanged() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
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
        assert!(redefine_class(&mut ctx, &runtime, name, superclass, slots, &[]).is_err());
        assert_eq!(vector_words(&ctx, class)?, before);
    }
    assert_eq!(
        redefine_class(&mut ctx, &runtime, name, Word::NIL, Word::NIL, &[]),
        Ok(true)
    );
    assert_eq!(vector_words(&ctx, class)?, before);
    Ok(())
}
