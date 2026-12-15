use super::*;

#[test]
fn dispatch_long_combination_helper_overrides_short_descriptor() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "BOTH-COMBINATION-FORMS")?;
    let short_key = scope.intern(&runtime, "NCL", SHORT_METHOD_COMBINATION_KEY_NAME)?;
    let helper_key = scope.intern(&runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    let truth = scope.root(Local::from_word(Word::TRUE));
    let nil = scope.root(Local::from_word(Word::NIL));
    set_symbol_plist_property(&mut scope, &runtime, name, short_key, truth)?;
    assert_eq!(
        short_combination_descriptor(&mut scope, &runtime, name)?
            .map(|value| scope.get(value).as_word()),
        Some(Word::TRUE)
    );
    set_symbol_plist_property(&mut scope, &runtime, name, helper_key, truth)?;
    assert!(short_combination_descriptor(&mut scope, &runtime, name)?.is_none());
    set_symbol_plist_property(&mut scope, &runtime, name, helper_key, nil)?;
    assert_eq!(
        short_combination_descriptor(&mut scope, &runtime, name)?
            .map(|value| scope.get(value).as_word()),
        Some(Word::TRUE)
    );
    set_symbol_plist_property(&mut scope, &runtime, name, short_key, nil)?;
    assert!(short_combination_descriptor(&mut scope, &runtime, name)?.is_none());
    Ok(())
}
