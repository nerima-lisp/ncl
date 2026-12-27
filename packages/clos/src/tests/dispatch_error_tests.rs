use super::*;

#[test]
fn dispatch_method_match_rejects_malformed_specializers() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let variable = scope.intern(&runtime, "NCL", "DISPATCH-ARG")?;
    let eql = scope.intern(&runtime, COMMON_LISP, "EQL")?;
    let variable_word = scope.get(variable).as_word();
    let eql_word = scope.get(eql).as_word();
    let missing = list(&mut scope, &runtime, &[variable_word])?;
    let malformed_eql = list(&mut scope, &runtime, &[eql_word])?;
    let words = [
        scope.get(variable).as_word(),
        scope.get(malformed_eql).as_word(),
    ];
    let eql_spec = list(&mut scope, &runtime, &words)?;
    for spec in [
        scope.get(missing).as_word(),
        scope.get(eql_spec).as_word(),
        Word::fixnum(3),
    ] {
        let specs = list(&mut scope, &runtime, &[spec])?;
        let spec_word = scope.get(specs).as_word();
        assert!(matches!(
            dispatch_method_match(scope.context_mut(), &runtime, spec_word, &[Word::fixnum(1)]),
            Err(ObjectError::TypeError)
        ));
    }
    assert!(matches!(
        dispatch_method_match(
            scope.context_mut(),
            &runtime,
            Word::fixnum(3),
            &[Word::fixnum(1)]
        ),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}
