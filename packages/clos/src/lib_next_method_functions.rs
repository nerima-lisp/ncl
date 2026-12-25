/// `#'call-next-method` and `#'next-method-p` as closures over this method.
fn next_method_function<'ctx>(
    scope: &mut ncl_object::Scope<'ctx>,
    runtime: &Runtime,
    fields: &ncl_object::HandleVec<'ctx>,
    rewrite: &MethodRewrite<'ctx>,
) -> Result<Option<ncl_object::Handle<'ctx>>, ObjectError> {
    let [Some(operator), Some(name)] = [0, 1].map(|index| fields.as_slice().get(index).copied())
    else {
        return Ok(None);
    };
    let function_name = scope.intern(runtime, COMMON_LISP, "FUNCTION")?;
    if scope.get(operator).as_word() != scope.get(function_name).as_word() {
        return Ok(None);
    }
    let name = scope.get(name).as_word();
    let nil = scope.root(ncl_object::Local::from_word(Word::NIL));
    if name == scope.get(rewrite.next_method_p_name).as_word()
        || name == scope.get(rewrite.next_method_p_user_name).as_word()
    {
        let body = make_form(scope, runtime, &[rewrite.next_method_p, rewrite.next_methods])?;
        let lambda = make_form(scope, runtime, &[rewrite.lambda_name, nil, body])?;
        return make_form(scope, runtime, &[function_name, lambda]).map(Some);
    }
    if name == scope.get(rewrite.call_next_name).as_word()
        || name == scope.get(rewrite.call_next_user_name).as_word()
    {
        let [rest, supplied, if_name] = intern_names(
            scope,
            runtime,
            [
                (COMMON_LISP, "&REST"),
                ("NCL", "SUPPLIED-ARGUMENTS"),
                (COMMON_LISP, "IF"),
            ],
        )?;
        let parameters = make_form(scope, runtime, &[rest, supplied])?;
        let arguments = make_form(
            scope,
            runtime,
            &[if_name, supplied, supplied, rewrite.current_arguments],
        )?;
        let body = make_form(
            scope,
            runtime,
            &[
                rewrite.call_next,
                rewrite.next_methods,
                arguments,
                rewrite.current_arguments,
            ],
        )?;
        let lambda = make_form(scope, runtime, &[rewrite.lambda_name, parameters, body])?;
        return make_form(scope, runtime, &[function_name, lambda]).map(Some);
    }
    Ok(None)
}
