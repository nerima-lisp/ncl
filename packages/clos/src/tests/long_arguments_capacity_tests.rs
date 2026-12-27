use super::*;

#[test]
fn long_combination_arguments_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    for count in [1, 4, 32] {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        register(&runtime, &mut ctx)?;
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
        check_recovery_from_each_allocation(&mut ctx, &runtime, &input, |ctx, input| {
            let expansion = define_method_combination_macro_builtin(
                ctx,
                &runtime,
                &BuiltinArgs::new(input),
                &mut MultipleValues::new(),
            )?;
            assert_eq!(symbol_name_string(ctx, car(ctx, expansion)?)?, "PROGN");
            Ok(true)
        })?;
    }
    Ok(())
}

#[test]
fn optional_init_forms_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let [whole, optional, w, x, y, z] = intern_names(
        &mut scope,
        &runtime,
        [
            (COMMON_LISP, "&WHOLE"),
            (COMMON_LISP, "&OPTIONAL"),
            ("NCL", "W"),
            ("NCL", "X"),
            ("NCL", "Y"),
            ("NCL", "Z"),
        ],
    )?;
    let generic = make_form(&mut scope, &runtime, &[x, optional, y, z])?;
    let y_parameter = make_form(&mut scope, &runtime, &[y, x])?;
    let z_parameter = make_form(&mut scope, &runtime, &[z, y])?;
    let arguments = make_form(
        &mut scope,
        &runtime,
        &[whole, w, x, optional, y_parameter, z_parameter],
    )?;
    let input = [arguments, generic, w].map(|handle| scope.get(handle).as_word());
    drop(scope);
    check_capacity_recovery(&mut ctx, &runtime, &input, |ctx, input| {
        let [arguments, generic, body] = input else {
            return Err(ObjectError::Layout);
        };
        let mut scope = Scope::new(ctx);
        let arguments = scope.root(Local::from_word(*arguments));
        let generic = scope.root(Local::from_word(*generic));
        let body = scope.root(Local::from_word(*body));
        let mapped = crate::lib_dispatch_custom_arguments::map_custom_arguments(
            &mut scope,
            &runtime,
            arguments,
            generic,
            body,
            &mut BuiltinFunctionCaller,
        )?;
        assert_eq!(mapped.forms.len(), 3);
        assert_eq!(mapped.value_bindings.len(), 2);
        let form = crate::lib_dispatch_custom_arguments::bind_values(
            &mut scope,
            &runtime,
            &mapped.value_bindings,
            body,
        )?;
        let operator = scope.car(form)?.as_word();
        assert_eq!(symbol_name_string(scope.context(), operator)?, "LET*");
        Ok(true)
    })
}
