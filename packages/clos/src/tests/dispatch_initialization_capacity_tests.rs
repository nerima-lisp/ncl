use super::*;

#[test]
fn dispatch_initialization_name_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "NCL", "NOT-INITIALIZATION")?;
    let input = [scope.get(name).as_word()];
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let mut scope = Scope::new(ctx);
        let name = scope.root(Local::from_word(
            input.first().ok_or(ObjectError::Layout)?.get(),
        ));
        assert!(!is_initialization_base_name(&mut scope, &runtime, name)?);
        Ok(true)
    })
}
