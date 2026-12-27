use super::*;

#[test]
fn defgeneric_expansion_recovers_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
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
    check_recovery_from_each_allocation(&mut ctx, &runtime, &input, |ctx, input| {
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

#[test]
fn setf_method_expansions_recover_after_capacity_exhaustion() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let defgeneric = scope.intern(&runtime, COMMON_LISP, "DEFGENERIC")?;
    let defmethod = scope.intern(&runtime, COMMON_LISP, "DEFMETHOD")?;
    let setf = scope.intern(&runtime, COMMON_LISP, "SETF")?;
    let declare = scope.intern(&runtime, COMMON_LISP, "DECLARE")?;
    let ignore = scope.intern(&runtime, COMMON_LISP, "IGNORE")?;
    let method = scope.intern(&runtime, "KEYWORD", "METHOD")?;
    let base = scope.intern(&runtime, "NCL", "CAPACITY-SETF-PLACE")?;
    let value = scope.intern(&runtime, "NCL", "CAPACITY-VALUE")?;
    let object = scope.intern(&runtime, "NCL", "CAPACITY-OBJECT")?;
    let name_words = [scope.get(setf).as_word(), scope.get(base).as_word()];
    let name = list(&mut scope, &runtime, &name_words)?;
    let lambda_words = [scope.get(value).as_word(), scope.get(object).as_word()];
    let lambda_list = list(&mut scope, &runtime, &lambda_words)?;
    let ignore_words = [scope.get(ignore).as_word(), scope.get(object).as_word()];
    let ignored = list(&mut scope, &runtime, &ignore_words)?;
    let declaration_words = [scope.get(declare).as_word(), scope.get(ignored).as_word()];
    let declaration = list(&mut scope, &runtime, &declaration_words)?;
    let documentation = scope.make_string(&runtime, &['d', 'o', 'c'])?;
    // A body of more than 4096 words, so one freed 4096-word block cannot hold it.
    let mut method_words = vec![
        scope.get(method).as_word(),
        scope.get(lambda_list).as_word(),
        scope.get(declaration).as_word(),
        scope.get(documentation).as_word(),
    ];
    method_words.extend(vec![scope.get(value).as_word(); 4096]);
    let method_option = list(&mut scope, &runtime, &method_words)?;
    let generic_words = [
        scope.get(defgeneric).as_word(),
        scope.get(name).as_word(),
        scope.get(lambda_list).as_word(),
        scope.get(method_option).as_word(),
    ];
    let generic_form = list(&mut scope, &runtime, &generic_words)?;
    let mut definition_words = vec![
        scope.get(defmethod).as_word(),
        scope.get(name).as_word(),
        scope.get(lambda_list).as_word(),
        scope.get(declaration).as_word(),
        scope.get(documentation).as_word(),
    ];
    definition_words.extend(vec![scope.get(value).as_word(); 4096]);
    let method_form = list(&mut scope, &runtime, &definition_words)?;
    let inputs = [
        scope.get(generic_form).as_word(),
        scope.get(method_form).as_word(),
    ];
    drop(scope);
    // Both forms stay rooted across the collections of either run.
    ncl_object::with_rooted_slice(&mut ctx, &inputs, |ctx, rooted| {
        for (position, builtin) in [
            defgeneric_macro_builtin
                as fn(
                    &mut ThreadContext,
                    &Runtime,
                    &BuiltinArgs<'_>,
                    &mut MultipleValues,
                ) -> Result<Word, ObjectError>,
            defmethod_macro_builtin,
        ]
        .into_iter()
        .enumerate()
        {
            let current = rooted.to_vec();
            check_capacity_recovery(ctx, &runtime, &current, |ctx, input| {
                let input = [*input.get(position).ok_or(ObjectError::Layout)?];
                let expansion = builtin(
                    ctx,
                    &runtime,
                    &BuiltinArgs::new(&input),
                    &mut MultipleValues::new(),
                )?;
                Ok(symbol_name_string(ctx, car(ctx, expansion)?)? == "PROGN")
            })?;
        }
        Ok(())
    })
}
