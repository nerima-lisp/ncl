use super::*;

#[test]
fn short_combination_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
    let name = scope.intern(&runtime, "NCL", "CAPACITY-SHORT")?;
    let words = [scope.get(define).as_word(), scope.get(name).as_word()];
    let form = list(&mut scope, &runtime, &words)?;
    let input = [scope.get(form).as_word()];
    drop(scope);
    check_recovery_from_each_allocation(&mut ctx, &runtime, &input, |ctx, input| {
        let expansion = define_method_combination_macro_builtin(
            ctx,
            &runtime,
            &BuiltinArgs::new(input),
            &mut MultipleValues::new(),
        )?;
        assert_eq!(symbol_name_string(ctx, car(ctx, expansion)?)?, "PROGN");
        Ok(true)
    })
}
