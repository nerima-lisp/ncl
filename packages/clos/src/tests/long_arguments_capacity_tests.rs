use super::*;

#[test]
fn long_combination_arguments_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    for count in [1, 4, 32] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        register(&runtime)?;
        let mut scope = Scope::new(&mut ctx);
        let define = scope.intern(&runtime, COMMON_LISP, "DEFINE-METHOD-COMBINATION")?;
        let name = scope.intern(&runtime, "NCL", "CAPACITY-LONG-ARGUMENTS")?;
        let arguments = scope.intern(&runtime, "KEYWORD", "ARGUMENTS")?;
        let variable = scope.intern(&runtime, "NCL", "ARG")?;
        let mut clause_words = vec![scope.get(arguments).as_word()];
        clause_words.extend(std::iter::repeat_n(scope.get(variable).as_word(), count));
        let clause = list(&mut scope, &runtime, &clause_words)?;
        let words = [
            scope.get(define).as_word(),
            scope.get(name).as_word(),
            Word::NIL,
            Word::NIL,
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
