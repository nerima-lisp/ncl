use super::*;
use crate::register;

#[test]
fn default_methods_reject_missing_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    for words in [&[Word::NIL][..], &[Word::NIL, Word::NIL][..]] {
        let result = slot_unbound_default_method_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(words),
            &mut MultipleValues::new(),
        );
        assert!(result.is_err());
    }
    let result = no_applicable_method_default_method_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[Word::NIL, Word::NIL]),
        &mut MultipleValues::new(),
    );
    assert!(result.is_err());
    Ok(())
}
