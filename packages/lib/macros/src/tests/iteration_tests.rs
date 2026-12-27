use super::*;

fn expand(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    input: Word,
) -> Result<Word, ObjectError> {
    let callback = callback_for(name).ok_or(ObjectError::UndefinedFunction)?;
    let input_args = [input];
    let args = ncl_object::BuiltinArgs::new(&input_args);
    callback(ctx, runtime, &args, &mut ncl_object::MultipleValues::new())
}

fn expand_without_arguments(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Word, ObjectError> {
    let callback = callback_for(name).ok_or(ObjectError::UndefinedFunction)?;
    callback(
        ctx,
        runtime,
        &ncl_object::BuiltinArgs::new(&[]),
        &mut ncl_object::MultipleValues::new(),
    )
}

/// `destructuring-bind` expands to a `let*` of `consp`/`car`/`cdr` accesses
/// (see `crate::destructuring`), not a `funcall` of an ordinary lambda: an
/// ordinary lambda list cannot express nested patterns, `&whole`, or a
/// dotted tail, and CLHS requires binding a mismatched shape to signal
/// rather than silently mis-bind. `tests/e2emacro.rs` asserts the evaluated
/// values end to end; this checks the expansion shape.
#[test]
fn destructuring_bind_expands_to_a_let_star_of_checked_accesses() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "DESTRUCTURING-BIND")?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let lambda_list = list(&mut ctx, &runtime, &[x])?;
    let input = list(&mut ctx, &runtime, &[operator, lambda_list, Word::NIL, x])?;
    let expansion = expand(&mut ctx, &runtime, "DESTRUCTURING-BIND", input)?;
    let parts = elements(&mut ctx, expansion)?;
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "LET*")?);
    let bindings = elements(&mut ctx, parts[1])?;
    // One binding for the source, one for `x`'s extraction, one to advance
    // past it, and one to check nothing is left over.
    assert_eq!(bindings.len(), 4);
    Ok(())
}

#[test]
fn iteration_macros_validate_specs_and_build_blocks() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let dolist = symbol(&mut ctx, &runtime, "DOLIST")?;
    let bad = list(&mut ctx, &runtime, &[dolist, x])?;
    assert_eq!(
        expand(&mut ctx, &runtime, "DOLIST", bad),
        Err(ObjectError::TypeError)
    );
    let spec = list(&mut ctx, &runtime, &[x, Word::NIL])?;
    let input = list(&mut ctx, &runtime, &[dolist, spec, x])?;
    let expansion = expand(&mut ctx, &runtime, "DOLIST", input)?;
    let parts = elements(&mut ctx, expansion)?;
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "BLOCK")?);
    let dotimes = symbol(&mut ctx, &runtime, "DOTIMES")?;
    let spec = list(&mut ctx, &runtime, &[x, Word::fixnum(2)])?;
    let input = list(&mut ctx, &runtime, &[dotimes, spec, x])?;
    let expansion = expand(&mut ctx, &runtime, "DOTIMES", input)?;
    let parts = elements(&mut ctx, expansion)?;
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "BLOCK")?);
    Ok(())
}
fn assert_declaration_placement(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    macro_name: &str,
    binding_operator: &str,
) -> Result<(), ObjectError> {
    let operator = symbol(ctx, runtime, macro_name)?;
    let block_operator = symbol(ctx, runtime, "BLOCK")?;
    let let_operator = symbol(ctx, runtime, binding_operator)?;
    let progn_operator = symbol(ctx, runtime, "PROGN")?;
    let tagbody_operator = symbol(ctx, runtime, "TAGBODY")?;
    let variable = symbol(ctx, runtime, "X")?;
    let misplaced_variable = symbol(ctx, runtime, "Y")?;
    let declare = symbol(ctx, runtime, "DECLARE")?;
    let ignore = symbol(ctx, runtime, "IGNORE")?;
    let declaration_spec = list(ctx, runtime, &[ignore, variable])?;
    let leading_declaration = list(ctx, runtime, &[declare, declaration_spec])?;
    let leading_declaration = ncl_object::HeapRootedWord::new(ctx, leading_declaration)?;
    let declaration_spec = list(ctx, runtime, &[ignore, variable])?;
    let second_leading_declaration = list(ctx, runtime, &[declare, declaration_spec])?;
    let second_leading_declaration =
        ncl_object::HeapRootedWord::new(ctx, second_leading_declaration)?;
    let misplaced_spec = list(ctx, runtime, &[ignore, misplaced_variable])?;
    let misplaced_declaration = list(ctx, runtime, &[declare, misplaced_spec])?;
    let misplaced_declaration = ncl_object::HeapRootedWord::new(ctx, misplaced_declaration)?;
    let before = symbol(ctx, runtime, "BEFORE")?;
    let after = symbol(ctx, runtime, "AFTER")?;
    let mut prefix = ncl_object::HeapRootedWords::default();
    match macro_name {
        "DOLIST" => {
            let spec = list(ctx, runtime, &[variable, Word::NIL])?;
            prefix.push(ctx, spec)?;
        }
        "DOTIMES" => {
            let spec = list(ctx, runtime, &[variable, Word::fixnum(1)])?;
            prefix.push(ctx, spec)?;
        }
        "DO" | "DO*" => {
            let variable_spec = list(ctx, runtime, &[variable, Word::fixnum(0)])?;
            let variable_spec = ncl_object::HeapRootedWord::new(ctx, variable_spec)?;
            let variable_specs = list(ctx, runtime, &[variable_spec.get()])?;
            prefix.push(ctx, variable_specs)?;
            let end_clause = list(ctx, runtime, &[Word::NIL])?;
            prefix.push(ctx, end_clause)?;
        }
        _ => return Err(ObjectError::TypeError),
    }
    let mut input_values = vec![operator];
    input_values.extend(prefix.iter().map(ncl_object::HeapRootedWord::get));
    input_values.extend([
        leading_declaration.get(),
        second_leading_declaration.get(),
        before,
        misplaced_declaration.get(),
        after,
    ]);
    let input = list(ctx, runtime, &input_values)?;
    let expansion_word = expand(ctx, runtime, macro_name, input)?;
    let expansion = ncl_object::HeapRootedWord::new(ctx, expansion_word)?;
    let block_parts = elements(ctx, expansion.get())?;
    assert_eq!(block_parts[0], block_operator);
    let let_form = ncl_object::HeapRootedWord::new(ctx, block_parts[2])?;
    let let_parts = elements(ctx, let_form.get())?;
    assert_eq!(let_parts[0], let_operator);
    assert_eq!(let_parts[2], leading_declaration.get());
    assert_eq!(let_parts[3], second_leading_declaration.get());
    let let_body = ncl_object::HeapRootedWord::new(ctx, let_parts[4])?;
    let tagbody = if macro_name == "DOLIST" {
        let progn_parts = elements(ctx, let_body.get())?;
        assert_eq!(progn_parts[0], progn_operator);
        ncl_object::HeapRootedWord::new(ctx, progn_parts[1])?
    } else {
        let_body
    };
    let tagbody_parts = elements(ctx, tagbody.get())?;
    assert_eq!(tagbody_parts[0], tagbody_operator);
    let before_index = tagbody_parts
        .iter()
        .position(|form| *form == before)
        .ok_or(ObjectError::TypeError)?;
    assert_eq!(tagbody_parts[before_index + 1], misplaced_declaration.get());
    assert_eq!(tagbody_parts[before_index + 2], after);
    Ok(())
}

#[test]
fn iteration_macros_move_only_leading_declarations_before_tagbody() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;

    assert_declaration_placement(&mut ctx, &runtime, "DOLIST", "LET")?;
    assert_declaration_placement(&mut ctx, &runtime, "DOTIMES", "LET")?;
    assert_declaration_placement(&mut ctx, &runtime, "DO", "LET")?;
    assert_declaration_placement(&mut ctx, &runtime, "DO*", "LET*")?;
    Ok(())
}

#[test]
fn dotimes_keeps_declarations_after_a_leading_string_in_tagbody() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;

    let dotimes = symbol(&mut ctx, &runtime, "DOTIMES")?;
    let variable = symbol(&mut ctx, &runtime, "X")?;
    let spec = list(&mut ctx, &runtime, &[variable, Word::fixnum(1)])?;
    let string_form =
        ncl_object::make_string(&mut ctx, &runtime, &"body".chars().collect::<Vec<_>>())?;
    let declare = symbol(&mut ctx, &runtime, "DECLARE")?;
    let ignore = symbol(&mut ctx, &runtime, "IGNORE")?;
    let declaration_spec = list(&mut ctx, &runtime, &[ignore, variable])?;
    let declaration = list(&mut ctx, &runtime, &[declare, declaration_spec])?;
    let input = list(
        &mut ctx,
        &runtime,
        &[dotimes, spec, string_form, declaration],
    )?;
    let expansion = expand(&mut ctx, &runtime, "DOTIMES", input)?;
    let block_parts = elements(&mut ctx, expansion)?;
    let let_form = ncl_object::HeapRootedWord::new(&ctx, block_parts[2])?;
    let let_parts = elements(&mut ctx, let_form.get())?;
    let tagbody = ncl_object::HeapRootedWord::new(&ctx, let_parts[2])?;
    let tagbody_parts = elements(&mut ctx, tagbody.get())?;

    assert_eq!(tagbody_parts[0], symbol(&mut ctx, &runtime, "TAGBODY")?);
    assert_eq!(tagbody_parts[3], string_form);
    assert_eq!(tagbody_parts[4], declaration);
    Ok(())
}
#[test]
fn iteration_macro_input_errors_and_optional_results_are_covered() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let x = symbol(&mut ctx, &runtime, "X")?;

    for name in ["DOLIST", "DOTIMES"] {
        let operator = symbol(&mut ctx, &runtime, name)?;
        let no_arguments = list(&mut ctx, &runtime, &[operator])?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, no_arguments),
            Err(ObjectError::TypeError)
        );

        let non_list_spec = list(&mut ctx, &runtime, &[operator, Word::fixnum(1)])?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, non_list_spec),
            Err(ObjectError::TypeError)
        );

        for spec in [
            list(&mut ctx, &runtime, &[])?,
            list(&mut ctx, &runtime, &[x])?,
            list(&mut ctx, &runtime, &[x, Word::NIL, Word::NIL, Word::NIL])?,
            list(&mut ctx, &runtime, &[Word::fixnum(1), Word::NIL])?,
        ] {
            let input = list(&mut ctx, &runtime, &[operator, spec])?;
            assert_eq!(
                expand(&mut ctx, &runtime, name, input),
                Err(ObjectError::TypeError)
            );
        }

        let spec = list(&mut ctx, &runtime, &[x, Word::NIL, x])?;
        let input = list(&mut ctx, &runtime, &[operator, spec])?;
        let expansion = expand(&mut ctx, &runtime, name, input)?;
        assert_eq!(
            elements(&mut ctx, expansion)?[0],
            symbol(&mut ctx, &runtime, "BLOCK")?
        );
    }

    let operator = symbol(&mut ctx, &runtime, "DESTRUCTURING-BIND")?;
    let no_arguments = list(&mut ctx, &runtime, &[operator])?;
    assert_eq!(
        expand(&mut ctx, &runtime, "DESTRUCTURING-BIND", no_arguments),
        Err(ObjectError::TypeError)
    );
    let missing_value = list(&mut ctx, &runtime, &[operator, x])?;
    assert_eq!(
        expand(&mut ctx, &runtime, "DESTRUCTURING-BIND", missing_value),
        Err(ObjectError::TypeError)
    );
    let no_body = list(&mut ctx, &runtime, &[operator, x, x])?;
    assert!(expand(&mut ctx, &runtime, "DESTRUCTURING-BIND", no_body).is_ok());

    assert_eq!(
        expand(&mut ctx, &runtime, "DOLIST", Word::NIL),
        Err(ObjectError::TypeError)
    );
    for name in [
        "DESTRUCTURING-BIND",
        "DOLIST",
        "DOTIMES",
        "DO-SYMBOLS",
        "DO-EXTERNAL-SYMBOLS",
        "DO-ALL-SYMBOLS",
        "WITH-PACKAGE-ITERATOR",
    ] {
        assert_eq!(
            expand(&mut ctx, &runtime, name, Word::NIL),
            Err(ObjectError::TypeError),
            "{name} malformed form"
        );
        assert_eq!(
            expand_without_arguments(&mut ctx, &runtime, name),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn do_symbols_macros_expand_with_declarations_and_blocks() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;

    let variable = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let declare = symbol(&mut ctx, &runtime, "DECLARE")?;
    let special = symbol(&mut ctx, &runtime, "SPECIAL")?;
    let special_spec = list(&mut ctx, &runtime, &[special, variable])?;
    let declaration = list(&mut ctx, &runtime, &[declare, special_spec])?;
    let block = symbol(&mut ctx, &runtime, "BLOCK")?;
    let let_symbol = symbol(&mut ctx, &runtime, "LET")?;

    for name in ["DO-SYMBOLS", "DO-EXTERNAL-SYMBOLS", "DO-ALL-SYMBOLS"] {
        let operator = symbol(&mut ctx, &runtime, name)?;
        let spec = list(&mut ctx, &runtime, &[variable])?;
        let input = list(&mut ctx, &runtime, &[operator, spec, declaration, variable])?;
        let expansion = expand(&mut ctx, &runtime, name, input)?;
        let parts = elements(&mut ctx, expansion)?;
        assert_eq!(parts[0], block, "{name}");
        let body = elements(&mut ctx, parts[2])?;
        assert_eq!(body[0], let_symbol, "{name}");
        assert_eq!(body[2], declaration, "{name}");

        let no_spec = list(&mut ctx, &runtime, &[operator])?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, no_spec),
            Err(ObjectError::TypeError),
            "{name}"
        );

        let malformed_input = list(&mut ctx, &runtime, &[operator, Word::fixnum(1)])?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, malformed_input),
            Err(ObjectError::TypeError),
            "{name}"
        );

        let dotted_input = ncl_object::make_cons(&mut ctx, &runtime, operator, Word::fixnum(1))?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, dotted_input),
            Err(ObjectError::TypeError),
            "{name}"
        );

        let bad_spec = list(&mut ctx, &runtime, &[])?;
        let bad_input = list(&mut ctx, &runtime, &[operator, bad_spec])?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, bad_input),
            Err(ObjectError::TypeError),
            "{name}"
        );

        let invalid_variable = list(&mut ctx, &runtime, &[Word::fixnum(1)])?;
        let invalid_input = list(&mut ctx, &runtime, &[operator, invalid_variable])?;
        assert_eq!(
            expand(&mut ctx, &runtime, name, invalid_input),
            Err(ObjectError::TypeError),
            "{name}"
        );
    }
    Ok(())
}

/// `with-package-iterator` binds the iterator state in a `let` and exposes
/// `name` as a local function over it; see `iteration_package_iterator.rs`.
#[test]
fn with_package_iterator_expands_to_a_let_over_a_local_function() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    let operator = symbol(&mut ctx, &runtime, "WITH-PACKAGE-ITERATOR")?;
    let next = symbol(&mut ctx, &runtime, "NEXT")?;
    let packages = symbol(&mut ctx, &runtime, "PACKAGES")?;
    let internal = symbol(&mut ctx, &runtime, "INTERNAL")?;
    let external = symbol(&mut ctx, &runtime, "EXTERNAL")?;
    let spec = list(&mut ctx, &runtime, &[next, packages, internal, external])?;
    let call = list(&mut ctx, &runtime, &[next])?;
    let input = list(&mut ctx, &runtime, &[operator, spec, call, call])?;
    let expansion = expand(&mut ctx, &runtime, "WITH-PACKAGE-ITERATOR", input)?;

    let parts = elements(&mut ctx, expansion)?;
    assert_eq!(parts[0], symbol(&mut ctx, &runtime, "LET")?);
    let bindings = elements(&mut ctx, parts[1])?;
    assert_eq!(bindings.len(), 1);
    let binding = elements(&mut ctx, bindings[0])?;
    let state_call = elements(&mut ctx, binding[1])?;
    assert_eq!(
        state_call[0],
        symbol(&mut ctx, &runtime, "NCL-EXT::%PACKAGE-ITERATOR-STATE")?
    );
    assert_eq!(state_call[1], packages);
    let quoted_types = elements(&mut ctx, state_call[2])?;
    assert_eq!(quoted_types[0], symbol(&mut ctx, &runtime, "QUOTE")?);
    assert_eq!(
        elements(&mut ctx, quoted_types[1])?,
        vec![internal, external]
    );

    let flet = elements(&mut ctx, parts[2])?;
    assert_eq!(flet[0], symbol(&mut ctx, &runtime, "FLET")?);
    assert_eq!(&flet[2..], &[call, call]);
    let definitions = elements(&mut ctx, flet[1])?;
    let definition = elements(&mut ctx, definitions[0])?;
    assert_eq!(definition[0], next);
    assert_eq!(definition[1], Word::NIL);
    let next_call = elements(&mut ctx, definition[2])?;
    assert_eq!(
        next_call[0],
        symbol(&mut ctx, &runtime, "NCL-EXT::%PACKAGE-ITERATOR-NEXT")?
    );
    assert_eq!(next_call[1], binding[0]);

    let no_types = list(&mut ctx, &runtime, &[next, packages])?;
    let input = list(&mut ctx, &runtime, &[operator, no_types])?;
    assert!(expand(&mut ctx, &runtime, "WITH-PACKAGE-ITERATOR", input).is_ok());

    for malformed in [
        list(&mut ctx, &runtime, &[next])?,
        list(&mut ctx, &runtime, &[Word::fixnum(1), packages])?,
    ] {
        let input = list(&mut ctx, &runtime, &[operator, malformed])?;
        assert_eq!(
            expand(&mut ctx, &runtime, "WITH-PACKAGE-ITERATOR", input),
            Err(ObjectError::TypeError)
        );
    }
    let no_spec = list(&mut ctx, &runtime, &[operator])?;
    assert_eq!(
        expand(&mut ctx, &runtime, "WITH-PACKAGE-ITERATOR", no_spec),
        Err(ObjectError::TypeError)
    );
    Ok(())
}
