use super::*;
use crate::register;

#[test]
fn default_methods_reject_missing_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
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

#[test]
fn defaulted_generic_functions_require_their_registered_builtins() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register_method_combination_packages(&mut ctx, &runtime)?;
    assert!(initialize_defaulted_generic_functions(&mut ctx, &runtime).is_err());
    Ok(())
}
