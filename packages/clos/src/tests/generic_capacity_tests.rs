use super::*;

#[test]
fn defgeneric_expansion_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let defgeneric = scope.intern(&runtime, COMMON_LISP, "DEFGENERIC")?;
    let name = scope.intern(&runtime, "NCL", "CAPACITY-GENERIC-EXPANSION")?;
    let variable = scope.intern(&runtime, "NCL", "CAPACITY-ARGUMENT")?;
    let arguments = vec![scope.get(variable).as_word(); 1024];
    let lambda_list = list(&mut scope, &runtime, &arguments)?;
    let words = [
        scope.get(defgeneric).as_word(),
        scope.get(name).as_word(),
        scope.get(lambda_list).as_word(),
    ];
    let form = list(&mut scope, &runtime, &words)?;
    let input = [scope.get(form).as_word()];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let expansion = defgeneric_macro_builtin(
            ctx,
            &runtime,
            &BuiltinArgs::new(input),
            &mut MultipleValues::new(),
        )?;
        assert_eq!(symbol_name_string(ctx, car(ctx, expansion)?)?, "PROGN");
        Ok(true)
    })
}
