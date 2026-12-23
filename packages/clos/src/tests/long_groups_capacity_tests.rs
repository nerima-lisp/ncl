use super::*;

#[test]
fn long_combination_groups_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    for count in [1, 4, 16] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        register(&runtime)?;
        let mut scope = Scope::new(&mut ctx);
        let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
        let name = scope.intern(&runtime, "NCL", "CAPACITY-LONG-GROUPS")?;
        let group = scope.intern(&runtime, "NCL", "METHODS")?;
        let qualifier = scope.intern(&runtime, "KEYWORD", "PRIMARY")?;
        let generic = scope.intern(&runtime, "KEYWORD", "GENERIC-FUNCTION")?;
        let variable = scope.intern(&runtime, "NCL", "GF")?;
        let group_words = [scope.get(group).as_word(), scope.get(qualifier).as_word()];
        let group_spec = list(&mut scope, &runtime, &group_words)?;
        let group_word = scope.get(group_spec).as_word();
        let group_list = list(&mut scope, &runtime, &vec![group_word; count])?;
        let clause_words = [scope.get(generic).as_word(), scope.get(variable).as_word()];
        let clause = list(&mut scope, &runtime, &clause_words)?;
        let words = [
            scope.get(define).as_word(),
            scope.get(name).as_word(),
            Word::NIL,
            scope.get(group_list).as_word(),
            scope.get(clause).as_word(),
        ];
        let form = list(&mut scope, &runtime, &words)?;
        let input = [scope.get(form).as_word()];
        drop(scope);
        check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
            let expansion = with_rooted_args(input, |args| {
                define_method_combination_macro_builtin(
                    ctx,
                    &runtime,
                    args,
                    &mut MultipleValues::new(),
                )
            })?;
            assert_eq!(symbol_name_string(ctx, car(ctx, expansion)?)?, "PROGN");
            Ok(true)
        })?;
    }
    Ok(())
}
