use super::*;

#[test]
fn short_descriptor_propagates_malformed_plist_errors() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "BAD-COMBINATION-PLIST")?;
    let helper = scope.intern(&runtime, "NCL", METHOD_COMBINATION_FUNCTION_KEY_NAME)?;
    let orphan = scope.intern(&runtime, "NCL", "ORPHAN-INDICATOR")?;
    let helper_word = scope.get(helper).as_word();
    let orphan_word = scope.get(orphan).as_word();
    for words in [vec![orphan_word], vec![helper_word, Word::NIL, orphan_word]] {
        let plist = list(&mut scope, &runtime, &words)?;
        let name_word = scope.get(name).as_word();
        let plist_word = scope.get(plist).as_word();
        ncl_object::set_symbol_plist(scope.context_mut(), name_word, plist_word)?;
        assert!(matches!(
            short_combination_descriptor(&mut scope, &runtime, name),
            Err(ObjectError::TypeError)
        ));
    }
    Ok(())
}
