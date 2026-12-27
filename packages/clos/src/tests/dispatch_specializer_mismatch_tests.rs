use super::*;

#[test]
fn dispatch_method_match_rejects_eql_mismatch_and_unknown_class() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let variable = scope.intern(&runtime, "NCL", "MISMATCH-ARG")?;
    let eql = scope.intern(&runtime, COMMON_LISP, "EQL")?;
    let unknown = scope.intern(&runtime, "NCL", "NO-SUCH-SPECIALIZER-CLASS")?;
    let eql_words = [scope.get(eql).as_word(), Word::fixnum(1)];
    let eql_form = list(&mut scope, &runtime, &eql_words)?;
    for (designator, mismatch) in [
        (scope.get(eql_form).as_word(), true),
        (scope.get(unknown).as_word(), false),
        (Word::fixnum(42), false),
    ] {
        let fields = [scope.get(variable).as_word(), designator];
        let spec = list(&mut scope, &runtime, &fields)?;
        let spec_word = scope.get(spec).as_word();
        let specs = list(&mut scope, &runtime, &[spec_word])?;
        let specializers_word = scope.get(specs).as_word();
        let result = dispatch_method_match(
            scope.context_mut(),
            &runtime,
            specializers_word,
            &[Word::fixnum(2)],
        );
        if mismatch {
            assert!(matches!(result, Ok(None)));
        } else {
            assert!(matches!(result, Err(ObjectError::TypeError)));
        }
    }
    Ok(())
}
