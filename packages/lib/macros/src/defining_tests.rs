use super::*;
fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    form: Word,
) -> Result<Word, ObjectError> {
    let mut values = ncl_object::MultipleValues::new();
    callback_for(name).ok_or(ObjectError::UndefinedFunction)?(runtime, ctx, &[form], &mut values)
}

#[test]
fn definition_expansions_have_a_progn_and_quoted_name() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "X")?;
    let operator = symbol(&mut ctx, &runtime, "DEFVAR")?;
    let form = list(&mut ctx, &runtime, &[operator, name])?;
    let expanded = call(&runtime, &mut ctx, "DEFVAR", form)?;
    let parts = elements(&mut ctx, expanded)?;
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "PROGN")?);
    assert_eq!(parts[1], Word::NIL);
    let result = elements(&mut ctx, parts[2])?;
    assert_eq!(result[0], symbol(&mut ctx, &runtime, "QUOTE")?);
    assert_eq!(result[1], name);
    Ok(())
}

#[test]
fn function_definitions_preserve_lambda_body() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "F")?;
    let body_operator = symbol(&mut ctx, &runtime, "BODY")?;
    let body = list(&mut ctx, &runtime, &[body_operator])?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let form = list(&mut ctx, &runtime, &[operator, name, Word::NIL, body])?;
    let expanded = call(&runtime, &mut ctx, "DEFUN", form)?;
    let expanded_parts = elements(&mut ctx, expanded)?;
    let setf = elements(&mut ctx, expanded_parts[1])?;
    assert_eq!(setf[0], symbol(&mut ctx, &runtime, "SETF")?);
    let place = elements(&mut ctx, setf[1])?;
    assert_eq!(place[0], symbol(&mut ctx, &runtime, "FDEFINITION")?);
    let function = elements(&mut ctx, setf[2])?;
    let lambda = elements(&mut ctx, function[1])?;
    assert_eq!(lambda[1], Word::NIL);
    let block = elements(&mut ctx, lambda[2])?;
    assert_eq!(block[0], symbol(&mut ctx, &runtime, "BLOCK")?);
    assert_eq!(block[1], name);
    assert_eq!(block[2], body);
    Ok(())
}

#[test]
fn setf_function_name_has_a_symbol_block_name() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let name = symbol(&mut ctx, &runtime, "ACCESSOR")?;
    let function_name = list(&mut ctx, &runtime, &[setf, name])?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let form = list(
        &mut ctx,
        &runtime,
        &[operator, function_name, Word::NIL, name],
    )?;
    let expanded = call(&runtime, &mut ctx, "DEFUN", form)?;
    let parts = elements(&mut ctx, expanded)?;
    let operation = elements(&mut ctx, parts[1])?;
    let function = elements(&mut ctx, operation[2])?;
    let lambda = elements(&mut ctx, function[1])?;
    let block = elements(&mut ctx, lambda[2])?;
    assert_eq!(block[1], name);
    Ok(())
}

#[test]
fn defun_rejects_malformed_compound_names() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let defun = symbol(&mut ctx, &runtime, "DEFUN")?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let other = symbol(&mut ctx, &runtime, "OTHER")?;
    let name = symbol(&mut ctx, &runtime, "NAME")?;
    for parts in [
        vec![setf],
        vec![setf, name, name],
        vec![other, name],
        vec![setf, Word::fixnum(7)],
    ] {
        let bad_name = list(&mut ctx, &runtime, &parts)?;
        let form = list(&mut ctx, &runtime, &[defun, bad_name, Word::NIL])?;
        assert!(matches!(
            call(&runtime, &mut ctx, "DEFUN", form),
            Err(ObjectError::TypeError)
        ));
    }
    Ok(())
}

#[test]
fn function_definitions_allow_an_empty_body() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "F")?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let form = list(&mut ctx, &runtime, &[operator, name, Word::NIL])?;
    let expanded = call(&runtime, &mut ctx, "DEFUN", form)?;
    let expanded_parts = elements(&mut ctx, expanded)?;
    let setf = elements(&mut ctx, expanded_parts[1])?;
    let function = elements(&mut ctx, setf[2])?;
    let lambda = elements(&mut ctx, function[1])?;
    let block = elements(&mut ctx, lambda[2])?;
    assert_eq!(
        (block[0], block[1], block.len()),
        (symbol(&mut ctx, &runtime, "BLOCK")?, name, 2)
    );
    Ok(())
}

#[test]
fn defun_expansion_survives_gc_stress_and_strict_forwarding() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "F")?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let parameter = symbol(&mut ctx, &runtime, "VALUE")?;
    let mut body = ncl_object::make_string(&mut ctx, &runtime, &['x'])?;
    ncl_object::with_root(&mut ctx, &mut body, |ctx, body| {
        let mut lambda_list = list(ctx, &runtime, &[parameter])?;
        ncl_object::with_root(ctx, &mut lambda_list, |ctx, lambda_list| {
            let form = list(
                ctx,
                &runtime,
                &[operator, name, lambda_list.get(), body.get()],
            )?;
            let roots = HeapRootedWords::new(ctx, &[form, body.get(), lambda_list.get()])?;
            ctx.set_strict_forwarding(true);
            ctx.set_gc_stress(true);

            let expanded = call(
                &runtime,
                ctx,
                "DEFUN",
                roots.first().ok_or(ObjectError::TypeError)?.get(),
            )?;
            let expanded = HeapRootedWord::new(ctx, expanded)?;
            ctx.collect(true)?;

            let expanded_parts = elements(ctx, expanded.get())?;
            let setf_form = expanded_parts
                .get(1)
                .copied()
                .ok_or(ObjectError::TypeError)?;
            let setf = elements(ctx, setf_form)?;
            let function_form = setf.get(2).copied().ok_or(ObjectError::TypeError)?;
            let function = elements(ctx, function_form)?;
            let lambda_form = function.get(1).copied().ok_or(ObjectError::TypeError)?;
            let lambda = elements(ctx, lambda_form)?;
            let block_form = lambda.get(2).copied().ok_or(ObjectError::TypeError)?;
            let block = elements(ctx, block_form)?;
            assert_eq!(
                (
                    lambda.get(1).copied().ok_or(ObjectError::TypeError)?,
                    block.get(2).copied().ok_or(ObjectError::TypeError)?,
                ),
                (
                    roots.get(2).ok_or(ObjectError::TypeError)?.get(),
                    roots.get(1).ok_or(ObjectError::TypeError)?.get(),
                )
            );
            Ok(())
        })
    })
}

#[test]
fn function_definitions_keep_declarations_and_docstrings_before_the_block()
-> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "F")?;
    let body = symbol(&mut ctx, &runtime, "BODY")?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let declare = symbol(&mut ctx, &runtime, "DECLARE")?;
    let block_symbol = symbol(&mut ctx, &runtime, "BLOCK")?;
    let ignore = symbol(&mut ctx, &runtime, "IGNORE")?;
    let variable = symbol(&mut ctx, &runtime, "VALUE")?;
    let mut declaration_spec = list(&mut ctx, &runtime, &[ignore, variable])?;

    ncl_object::with_root(&mut ctx, &mut declaration_spec, |ctx, declaration_spec| {
        let mut declaration = list(ctx, &runtime, &[declare, declaration_spec.get()])?;
        ncl_object::with_root(ctx, &mut declaration, |ctx, declaration| {
            let mut docstring = ncl_object::make_string(ctx, &runtime, &['d', 'o', 'c'])?;
            ncl_object::with_root(ctx, &mut docstring, |ctx, docstring| {
                let form = list(
                    ctx,
                    &runtime,
                    &[
                        operator,
                        name,
                        Word::NIL,
                        declaration.get(),
                        docstring.get(),
                        body,
                    ],
                )?;
                let expanded = call(&runtime, ctx, "DEFUN", form)?;
                let expanded_parts = elements(ctx, expanded)?;
                let setf = elements(ctx, expanded_parts[1])?;
                let function = elements(ctx, setf[2])?;
                let lambda = elements(ctx, function[1])?;
                let block = elements(ctx, lambda[4])?;
                assert_eq!(
                    (lambda[2], lambda[3], block[0], block[1], block[2]),
                    (declaration.get(), docstring.get(), block_symbol, name, body)
                );
                Ok(())
            })
        })
    })
}

#[test]
fn malformed_definition_is_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let form = list(&mut ctx, &runtime, &[operator])?;
    let mut values = ncl_object::MultipleValues::new();
    assert_eq!(
        defun(&runtime, &mut ctx, &[form], &mut values),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn malformed_lambda_list_is_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let operator = symbol(&mut ctx, &runtime, "DEFUN")?;
    let name = symbol(&mut ctx, &runtime, "F")?;
    let bad_lambda_list = symbol(&mut ctx, &runtime, "ARGS")?;
    let form = list(&mut ctx, &runtime, &[operator, name, bad_lambda_list])?;
    let mut values = ncl_object::MultipleValues::new();
    assert_eq!(
        defun(&runtime, &mut ctx, &[form], &mut values),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

#[test]
fn macro_and_setf_definitions_target_runtime_places() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "M")?;
    let body = symbol(&mut ctx, &runtime, "BODY")?;

    let defmacro = symbol(&mut ctx, &runtime, "DEFMACRO")?;
    let macro_form = list(&mut ctx, &runtime, &[defmacro, name, Word::NIL, body])?;
    let macro_expansion = call(&runtime, &mut ctx, "DEFMACRO", macro_form)?;
    let macro_parts = elements(&mut ctx, macro_expansion)?;
    let macro_setf = elements(&mut ctx, macro_parts[1])?;
    let macro_place = elements(&mut ctx, macro_setf[1])?;
    assert_eq!(
        macro_place[0],
        symbol(&mut ctx, &runtime, "MACRO-FUNCTION")?
    );

    let compiler_macro = symbol(&mut ctx, &runtime, "DEFINE-COMPILER-MACRO")?;
    let compiler_form = list(&mut ctx, &runtime, &[compiler_macro, name, Word::NIL, body])?;
    let compiler_expansion = call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", compiler_form)?;
    let compiler_parts = elements(&mut ctx, compiler_expansion)?;
    let compiler_setf = elements(&mut ctx, compiler_parts[1])?;
    let compiler_place = elements(&mut ctx, compiler_setf[1])?;
    assert_eq!(
        compiler_place[0],
        symbol(&mut ctx, &runtime, "COMPILER-MACRO-FUNCTION")?
    );

    let defsetf = symbol(&mut ctx, &runtime, "DEFSETF")?;
    let accessor = symbol(&mut ctx, &runtime, "ACCESSOR")?;
    let updater = symbol(&mut ctx, &runtime, "UPDATER")?;
    let setf_form = list(&mut ctx, &runtime, &[defsetf, accessor, updater])?;
    let setf_expansion = call(&runtime, &mut ctx, "DEFSETF", setf_form)?;
    let setf_parts = elements(&mut ctx, setf_expansion)?;
    let setf_operation = elements(&mut ctx, setf_parts[1])?;
    let get_place = elements(&mut ctx, setf_operation[1])?;
    assert_eq!(get_place[0], symbol(&mut ctx, &runtime, "GET")?);
    Ok(())
}

#[test]
fn compiler_macro_lambda_accepts_whole_environment_and_optional_arguments()
-> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "COMPILER-TEST")?;
    let operator = symbol(&mut ctx, &runtime, "DEFINE-COMPILER-MACRO")?;
    let whole = symbol(&mut ctx, &runtime, "&WHOLE")?;
    let form_name = symbol(&mut ctx, &runtime, "FORM")?;
    let optional = symbol(&mut ctx, &runtime, "&OPTIONAL")?;
    let environment = symbol(&mut ctx, &runtime, "&ENVIRONMENT")?;
    let env_name = symbol(&mut ctx, &runtime, "ENV")?;
    let argument = symbol(&mut ctx, &runtime, "ARG")?;
    let pattern = list(
        &mut ctx,
        &runtime,
        &[whole, form_name, optional, argument, environment, env_name],
    )?;
    let form = list(&mut ctx, &runtime, &[operator, name, pattern, form_name])?;
    let expansion = call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", form)?;
    let prog = elements(&mut ctx, expansion)?;
    let setf = elements(&mut ctx, prog[1])?;
    let function = elements(&mut ctx, setf[2])?;
    let lambda = elements(&mut ctx, function[1])?;
    let parameters = elements(&mut ctx, lambda[1])?;
    assert_eq!(parameters.len(), 2);
    assert_eq!(parameters[1], env_name);
    Ok(())
}

#[test]
fn compiler_macro_rejects_missing_or_repeated_environment() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "COMPILER-ENV-TEST")?;
    let operator = symbol(&mut ctx, &runtime, "DEFINE-COMPILER-MACRO")?;
    let marker = symbol(&mut ctx, &runtime, "&ENVIRONMENT")?;
    let env = symbol(&mut ctx, &runtime, "ENV")?;
    for items in [&[marker][..], &[marker, env, marker, env][..]] {
        let pattern = list(&mut ctx, &runtime, items)?;
        let form = list(&mut ctx, &runtime, &[operator, name, pattern, Word::NIL])?;
        assert_eq!(
            call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", form),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn compiler_macro_accepts_and_validates_setf_names() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    assert_eq!(
        define_compiler_macro(
            &runtime,
            &mut ctx,
            &[],
            &mut ncl_object::MultipleValues::new()
        ),
        Err(ObjectError::TypeError)
    );
    let operator = symbol(&mut ctx, &runtime, "DEFINE-COMPILER-MACRO")?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let name = symbol(&mut ctx, &runtime, "ACCESSOR")?;
    let wrong_form_operator = symbol(&mut ctx, &runtime, "DEFMACRO")?;
    let wrong_form = list(&mut ctx, &runtime, &[wrong_form_operator, name, Word::NIL])?;
    assert_eq!(
        call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", wrong_form),
        Err(ObjectError::TypeError)
    );
    let missing_name = list(&mut ctx, &runtime, &[operator])?;
    assert_eq!(
        call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", missing_name),
        Err(ObjectError::TypeError)
    );
    let missing_lambda = list(&mut ctx, &runtime, &[operator, name])?;
    assert_eq!(
        call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", missing_lambda),
        Err(ObjectError::TypeError)
    );
    let valid = list(&mut ctx, &runtime, &[setf, name])?;
    let form = list(&mut ctx, &runtime, &[operator, valid, Word::NIL])?;
    assert!(call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", form).is_ok());
    let wrong_operator = list(&mut ctx, &runtime, &[name, name])?;
    let missing = list(&mut ctx, &runtime, &[setf])?;
    let non_symbol = list(&mut ctx, &runtime, &[setf, Word::fixnum(1)])?;
    for bad in [wrong_operator, missing, non_symbol, Word::fixnum(3)] {
        let form = list(&mut ctx, &runtime, &[operator, bad, Word::NIL])?;
        assert_eq!(
            call(&runtime, &mut ctx, "DEFINE-COMPILER-MACRO", form),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn define_setf_expander_accepts_its_own_operator() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let operator = symbol(&mut ctx, &runtime, "DEFINE-SETF-EXPANDER")?;
    let name = symbol(&mut ctx, &runtime, "ACCESSOR")?;
    let argument = symbol(&mut ctx, &runtime, "ARGUMENT")?;
    let parameters = list(&mut ctx, &runtime, &[argument])?;
    let form = list(&mut ctx, &runtime, &[operator, name, parameters, argument])?;
    let expansion = call(&runtime, &mut ctx, "DEFINE-SETF-EXPANDER", form)?;
    let parts = elements(&mut ctx, expansion)?;
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "PROGN")?);
    Ok(())
}

#[test]
fn define_setf_expander_rejects_malformed_definitions() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let callback = callback_for("DEFINE-SETF-EXPANDER").ok_or(ObjectError::UndefinedFunction)?;
    let mut values = ncl_object::MultipleValues::new();
    assert!(matches!(
        callback(&runtime, &mut ctx, &[], &mut values),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        call(&runtime, &mut ctx, "DEFINE-SETF-EXPANDER", Word::fixnum(7)),
        Err(ObjectError::TypeError)
    ));
    let operator = symbol(&mut ctx, &runtime, "DEFINE-SETF-EXPANDER")?;
    let other = symbol(&mut ctx, &runtime, "OTHER")?;
    let name = symbol(&mut ctx, &runtime, "PLACE")?;
    let dotted = ncl_object::make_cons(&mut ctx, &runtime, operator, Word::fixnum(1))?;
    assert!(matches!(
        call(&runtime, &mut ctx, "DEFINE-SETF-EXPANDER", dotted),
        Err(ObjectError::TypeError)
    ));
    let whole = symbol(&mut ctx, &runtime, "&WHOLE")?;
    let invalid_lambda = list(&mut ctx, &runtime, &[whole])?;
    for words in [
        vec![],
        vec![other, name, Word::NIL],
        vec![operator],
        vec![operator, name],
        vec![operator, Word::fixnum(2), Word::NIL],
        vec![operator, name, invalid_lambda],
    ] {
        let form = list(&mut ctx, &runtime, &words)?;
        let result = call(&runtime, &mut ctx, "DEFINE-SETF-EXPANDER", form);
        assert!(
            matches!(result, Err(ObjectError::TypeError)),
            "{words:?}: {result:?}"
        );
    }
    Ok(())
}

#[test]
fn symbol_macro_definitions_quote_the_expansion() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "PLACE")?;
    let operator = symbol(&mut ctx, &runtime, "DEFINE-SYMBOL-MACRO")?;
    let car = symbol(&mut ctx, &runtime, "CAR")?;
    let expansion = list(&mut ctx, &runtime, &[car, name])?;
    let form = list(&mut ctx, &runtime, &[operator, name, expansion])?;
    let expanded = call(&runtime, &mut ctx, "DEFINE-SYMBOL-MACRO", form)?;
    let definition = elements(&mut ctx, expanded)?;
    let setf = elements(&mut ctx, definition[1])?;
    let value = elements(&mut ctx, setf[2])?;
    assert_eq!(value[0], symbol(&mut ctx, &runtime, "QUOTE")?);
    assert_eq!(value[1], expansion);
    Ok(())
}

#[test]
fn malformed_symbol_macro_definitions_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "PLACE")?;
    let operator = symbol(&mut ctx, &runtime, "DEFINE-SYMBOL-MACRO")?;
    for words in [
        vec![operator],
        vec![operator, name],
        vec![operator, Word::fixnum(1), Word::NIL],
    ] {
        let form = list(&mut ctx, &runtime, &words)?;
        let result = call(&runtime, &mut ctx, "DEFINE-SYMBOL-MACRO", form);
        assert!(
            matches!(result, Err(ObjectError::TypeError)),
            "{words:?}: {result:?}"
        );
    }
    Ok(())
}

#[test]
fn callback_registry_covers_requested_definers() {
    for name in [
        "DEFUN",
        "DEFMACRO",
        "DEFVAR",
        "DEFPARAMETER",
        "DEFTYPE",
        "DEFCONSTANT",
        "DEFINE-SYMBOL-MACRO",
        "DEFINE-COMPILER-MACRO",
        "DEFSETF",
        "DEFINE-SETF-EXPANDER",
    ] {
        assert!(callback_for(name).is_some(), "{name}");
    }
}
