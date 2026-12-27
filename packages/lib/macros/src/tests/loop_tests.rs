use super::r#loop::*;
use super::*;

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

#[test]
fn expands_simple_loop_body_into_a_repeating_tagbody() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let progn = symbol(&mut ctx, &runtime, "PROGN")?;
    let body_form = list(&mut ctx, &runtime, &[progn, Word::fixnum(17)])?;
    let ast = parse_loop(&mut ctx, &runtime, &[body_form])?;

    assert_eq!(ast.simple_body.as_deref(), Some(&[body_form][..]));
    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    let block = elements(&mut ctx, expansion)?;
    assert_eq!(block.first(), Some(&symbol(&mut ctx, &runtime, "BLOCK")?));
    assert_eq!(block.get(1), Some(&Word::NIL));
    let tagbody = elements(&mut ctx, *block.get(2).ok_or(ObjectError::TypeError)?)?;
    assert_eq!(
        tagbody.first(),
        Some(&symbol(&mut ctx, &runtime, "TAGBODY")?)
    );
    assert_eq!(tagbody.get(2), Some(&body_form));
    let go = elements(&mut ctx, *tagbody.get(3).ok_or(ObjectError::TypeError)?)?;
    assert_eq!(go.first(), Some(&symbol(&mut ctx, &runtime, "GO")?));
    assert_eq!(go.get(1), tagbody.get(1));
    Ok(())
}

#[test]
fn rejects_atomic_loop_heads() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let colect = symbol(&mut ctx, &runtime, "COLECT")?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    assert!(parse_loop(&mut ctx, &runtime, &[colect, x]).is_err());
    assert!(ctx.take_pending_lisp_error().is_some());
    assert!(parse_loop(&mut ctx, &runtime, &[Word::fixnum(1)]).is_err());
    Ok(())
}

/// The first subtree of `tree`, in evaluation order, that `matches` accepts.
fn find_form(
    ctx: &mut ThreadContext,
    tree: Word,
    matches: &impl Fn(&[Word]) -> bool,
) -> Result<Option<Vec<Word>>, ObjectError> {
    if !tree.is_cons() {
        return Ok(None);
    }
    let items = elements(ctx, tree)?;
    if matches(&items) {
        return Ok(Some(items));
    }
    for item in items {
        if let Some(found) = find_form(ctx, item, matches)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn contains_form(
    ctx: &mut ThreadContext,
    tree: Word,
    expected: &[Word],
) -> Result<bool, ObjectError> {
    Ok(find_form(ctx, tree, &|items| items == expected)?.is_some())
}

fn initial_binding(
    ctx: &mut ThreadContext,
    expansion: Word,
    variable: Word,
) -> Result<Word, ObjectError> {
    // A binding is the only two-element list headed by the variable.
    find_form(ctx, expansion, &|items| {
        items.len() == 2 && items.first() == Some(&variable)
    })?
    .and_then(|binding| binding.get(1).copied())
    .ok_or(ObjectError::TypeError)
}

fn assert_declares(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    expansion: Word,
    type_spec: Word,
    variable: Word,
) -> Result<(), ObjectError> {
    let type_operator = symbol(ctx, runtime, "TYPE")?;
    assert!(contains_form(
        ctx,
        expansion,
        &[type_operator, type_spec, variable]
    )?);
    Ok(())
}

fn assert_initial_binding_matches_type(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    expansion: Word,
    variable: Word,
    type_spec: Word,
) -> Result<(), ObjectError> {
    let value = initial_binding(ctx, expansion, variable)?;
    let specifier =
        ncl_types::parse_type_specifier(ctx, type_spec).map_err(|_| ObjectError::TypeError)?;
    assert!(
        ncl_types::typep(ctx, runtime, value, &specifier).map_err(|_| ObjectError::TypeError)?,
        "generated placeholder does not satisfy the declared LOOP type"
    );
    Ok(())
}

#[test]
fn parses_typed_iteration_and_accumulation_clauses() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let from = symbol(&mut ctx, &runtime, "FROM")?;
    let to = symbol(&mut ctx, &runtime, "TO")?;
    let collect = symbol(&mut ctx, &runtime, "COLLECT")?;
    let input = [
        symbol(&mut ctx, &runtime, "FOR")?,
        x,
        from,
        Word::fixnum(1),
        to,
        Word::fixnum(3),
        collect,
        x,
    ];
    let ast = parse_loop(&mut ctx, &runtime, &input)?;
    assert!(matches!(ast.clauses[0], LoopClause::For(ForClause { .. })));
    assert!(matches!(
        ast.clauses[1],
        LoopClause::Accumulate {
            kind: AccumulatorKind::Collect,
            ..
        }
    ));
    Ok(())
}

#[test]
fn expands_clhs_typed_with_and_for_variables() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let with_variable = symbol(&mut ctx, &runtime, "Q")?;
    let for_variable = symbol(&mut ctx, &runtime, "I")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let equals = symbol(&mut ctx, &runtime, "=")?;
    let from = symbol(&mut ctx, &runtime, "FROM")?;
    let to = symbol(&mut ctx, &runtime, "TO")?;
    let do_word = symbol(&mut ctx, &runtime, "DO")?;
    let ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            with_word,
            with_variable,
            fixnum,
            equals,
            Word::fixnum(1),
            for_word,
            for_variable,
            fixnum,
            from,
            Word::fixnum(0),
            to,
            Word::fixnum(1),
            do_word,
            with_variable,
        ],
    )?;

    assert!(matches!(
        ast.clauses.as_slice(),
        [
            LoopClause::With {
                variable,
                type_spec: Some(with_type),
                has_init: true,
                init,
            },
            LoopClause::WithEnd,
            LoopClause::For(ForClause {
                variable: parsed_for,
                type_spec: Some(for_type),
                ..
            }),
            LoopClause::Do(_),
        ] if *variable == with_variable
            && *with_type == fixnum
            && *init == Word::fixnum(1)
            && *parsed_for == for_variable
            && *for_type == fixnum
    ));

    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    assert_declares(&mut ctx, &runtime, expansion, fixnum, with_variable)?;
    assert_declares(&mut ctx, &runtime, expansion, fixnum, for_variable)?;
    Ok(())
}

#[test]
fn parses_typed_in_and_across_iteration_forms() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let in_word = symbol(&mut ctx, &runtime, "IN")?;
    let sequence = symbol(&mut ctx, &runtime, "SEQUENCE")?;
    let across_word = symbol(&mut ctx, &runtime, "ACROSS")?;
    let vector = symbol(&mut ctx, &runtime, "VECTOR")?;
    let integer_range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(0), Word::fixnum(10)],
    )?;
    let sequence_variable = symbol(&mut ctx, &runtime, "ITEM")?;
    let sequence_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            sequence_variable,
            of_type,
            integer_range,
            in_word,
            sequence,
        ],
    )?;
    assert!(matches!(
        sequence_ast.clauses.as_slice(),
        [LoopClause::In {
            variable,
            type_spec: Some(type_spec),
            on: false,
            ..
        }] if *variable == sequence_variable && *type_spec == integer_range
    ));

    let across_variable = symbol(&mut ctx, &runtime, "ELEMENT")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let across_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, across_variable, fixnum, across_word, vector],
    )?;
    assert!(matches!(
        across_ast.clauses.as_slice(),
        [LoopClause::Across {
            variable,
            type_spec: Some(type_spec),
            ..
        }] if *variable == across_variable && *type_spec == fixnum
    ));
    Ok(())
}

#[test]
fn parses_typed_package_and_hash_iteration_forms() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let being = symbol(&mut ctx, &runtime, "BEING")?;
    let each = symbol(&mut ctx, &runtime, "EACH")?;
    let symbol_word = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let of = symbol(&mut ctx, &runtime, "OF")?;
    let package = symbol(&mut ctx, &runtime, "PACKAGE")?;
    let hash_key = symbol(&mut ctx, &runtime, "HASH-KEY")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let integer_range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(0), Word::fixnum(10)],
    )?;
    let package_variable = symbol(&mut ctx, &runtime, "PACKAGE-SYMBOL")?;
    let package_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            package_variable,
            of_type,
            integer_range,
            being,
            each,
            symbol_word,
            of,
            package,
        ],
    )?;
    assert!(matches!(
        package_ast.clauses.as_slice(),
        [LoopClause::Package(PackageClause {
            variable,
            type_spec: Some(type_spec),
            ..
        })] if *variable == package_variable && *type_spec == integer_range
    ));

    let key_variable = symbol(&mut ctx, &runtime, "KEY")?;
    let hash_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            key_variable,
            of_type,
            integer_range,
            being,
            each,
            hash_key,
            of,
            table,
        ],
    )?;
    assert!(matches!(
        hash_ast.clauses.as_slice(),
        [LoopClause::Hash(HashClause {
            variable,
            type_spec: Some(type_spec),
            ..
        })] if *variable == key_variable && *type_spec == integer_range
    ));
    Ok(())
}

#[test]
fn parses_typed_with_and_equals_then_forms() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let equals = symbol(&mut ctx, &runtime, "=")?;
    let then = symbol(&mut ctx, &runtime, "THEN")?;
    let integer_range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(0), Word::fixnum(10)],
    )?;
    let with_variable = symbol(&mut ctx, &runtime, "Q")?;
    let with_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, with_variable, of_type, integer_range],
    )?;
    assert!(matches!(
        with_ast.clauses.as_slice(),
        [LoopClause::With {
            variable,
            type_spec: Some(type_spec),
            has_init: false,
            init: Word::NIL,
        }] if *variable == with_variable && *type_spec == integer_range
    ));

    let equals_variable = symbol(&mut ctx, &runtime, "VALUE")?;
    let equals_then_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            equals_variable,
            of_type,
            integer_range,
            equals,
            Word::fixnum(1),
            then,
            Word::fixnum(2),
        ],
    )?;
    assert!(matches!(
        equals_then_ast.clauses.as_slice(),
        [LoopClause::EqualsThen {
            variable,
            type_spec: Some(type_spec),
            ..
        }] if *variable == equals_variable && *type_spec == integer_range
    ));
    Ok(())
}

#[test]
fn typed_with_defaults_match_type_specs() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let integer_range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(0), Word::fixnum(10)],
    )?;
    let with_variable = symbol(&mut ctx, &runtime, "WITH-VALUE")?;
    for type_name in ["FIXNUM", "FLOAT", "T"] {
        let type_spec = symbol(&mut ctx, &runtime, type_name)?;
        let ast = parse_loop(&mut ctx, &runtime, &[with_word, with_variable, type_spec])?;
        assert!(matches!(
            ast.clauses.as_slice(),
            [LoopClause::With {
                has_init: false,
                type_spec: Some(parsed),
                ..
            }] if *parsed == type_spec
        ));
        let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
        assert_initial_binding_matches_type(
            &mut ctx,
            &runtime,
            expansion,
            with_variable,
            type_spec,
        )?;
        match type_name {
            "FIXNUM" => assert_eq!(
                initial_binding(&mut ctx, expansion, with_variable)?,
                Word::fixnum(0)
            ),
            "T" => assert_eq!(
                initial_binding(&mut ctx, expansion, with_variable)?,
                Word::NIL
            ),
            _ => {}
        }
    }

    let empty_type_variable = symbol(&mut ctx, &runtime, "EMPTY-TYPE-VALUE")?;
    let empty_type = symbol(&mut ctx, &runtime, "NIL")?;
    let empty_type_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, empty_type_variable, empty_type],
    )?;
    assert!(matches!(
        empty_type_ast.clauses.as_slice(),
        [LoopClause::With {
            has_init: false,
            type_spec: Some(parsed_type),
            ..
        }] if *parsed_type == empty_type
    ));
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &empty_type_ast),
        Err(ObjectError::TypeError)
    ));
    assert!(ctx.take_pending_lisp_error().is_some());

    let complex_variable = symbol(&mut ctx, &runtime, "COMPLEX-TYPE")?;
    let complex_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, complex_variable, of_type, integer_range],
    )?;
    let complex_expansion = expand_loop_ast(&mut ctx, &runtime, &complex_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        complex_expansion,
        complex_variable,
        integer_range,
    )?;
    assert_declares(
        &mut ctx,
        &runtime,
        complex_expansion,
        integer_range,
        complex_variable,
    )?;
    Ok(())
}

#[test]
fn unqualified_loop_type_specs_are_clhs_simple_types() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let from = symbol(&mut ctx, &runtime, "FROM")?;
    let variable = symbol(&mut ctx, &runtime, "TYPE-VALUE")?;

    for type_name in ["FIXNUM", "FLOAT", "T", "NIL"] {
        let type_spec = symbol(&mut ctx, &runtime, type_name)?;
        let ast = parse_loop(&mut ctx, &runtime, &[with_word, variable, type_spec])?;
        assert!(matches!(
            ast.clauses.as_slice(),
            [LoopClause::With {
                type_spec: Some(parsed),
                ..
            }] if *parsed == type_spec
        ));
    }

    for type_name in ["NULL", "STRING"] {
        let type_spec = symbol(&mut ctx, &runtime, type_name)?;
        assert_eq!(
            parse_loop(&mut ctx, &runtime, &[with_word, variable, type_spec]),
            Err(ObjectError::TypeError),
            "{type_name}"
        );
        assert!(ctx.take_pending_lisp_error().is_some(), "{type_name}");
    }

    let string_type = symbol(&mut ctx, &runtime, "STRING")?;
    let explicit_with = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, variable, of_type, string_type],
    )?;
    assert!(matches!(
        explicit_with.clauses.as_slice(),
        [LoopClause::With {
            type_spec: Some(parsed),
            ..
        }] if *parsed == string_type
    ));
    let explicit_for = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            variable,
            of_type,
            string_type,
            from,
            Word::fixnum(1),
        ],
    )?;
    assert!(matches!(
        explicit_for.clauses.as_slice(),
        [LoopClause::For(ForClause {
            type_spec: Some(parsed),
            ..
        })] if *parsed == string_type
    ));
    assert_eq!(
        parse_loop(
            &mut ctx,
            &runtime,
            &[for_word, variable, string_type, from, Word::fixnum(1)],
        ),
        Err(ObjectError::TypeError)
    );
    assert!(ctx.take_pending_lisp_error().is_some());
    Ok(())
}

#[test]
fn typed_type_errors_distinguish_invalid_specs_from_unsupported_defaults() -> Result<(), ObjectError>
{
    let (runtime, mut ctx) = fixture()?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let unsupported_range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(5), Word::fixnum(10)],
    )?;
    let unsupported_variable = symbol(&mut ctx, &runtime, "UNSUPPORTED-TYPE")?;
    let unsupported_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, unsupported_variable, of_type, unsupported_range],
    )?;
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &unsupported_ast),
        Err(ObjectError::TypeError)
    ));
    let Some(ncl_object::LispError::SimpleError { format_control, .. }) =
        ctx.take_pending_lisp_error()
    else {
        panic!("unsupported default should set a simple error");
    };
    let unsupported_message = (0..ncl_object::string_length(&ctx, format_control)?)
        .map(|index| ncl_object::string_ref(&ctx, format_control, index))
        .collect::<std::result::Result<String, _>>()?;
    assert_eq!(
        unsupported_message,
        "Unsupported LOOP type default: no supported initial value satisfies the type specifier"
    );

    let invalid_variable = symbol(&mut ctx, &runtime, "INVALID-TYPE")?;
    let invalid_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, invalid_variable, of_type, Word::fixnum(42)],
    )?;
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &invalid_ast),
        Err(ObjectError::TypeError)
    ));
    let Some(ncl_object::LispError::SimpleError { format_control, .. }) =
        ctx.take_pending_lisp_error()
    else {
        panic!("invalid type specifier should set a simple error");
    };
    let invalid_message = (0..ncl_object::string_length(&ctx, format_control)?)
        .map(|index| ncl_object::string_ref(&ctx, format_control, index))
        .collect::<std::result::Result<String, _>>()?;
    assert_eq!(invalid_message, "Invalid LOOP type specifier");
    Ok(())
}

#[test]
fn satisfies_type_without_an_initial_value_is_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let variable = symbol(&mut ctx, &runtime, "SATISFIES-TYPE")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let satisfies = symbol(&mut ctx, &runtime, "SATISFIES")?;
    let predicate = symbol(&mut ctx, &runtime, "EVENP")?;
    let specifier = list(&mut ctx, &runtime, &[satisfies, predicate])?;
    let ast = parse_loop(
        &mut ctx,
        &runtime,
        &[with_word, variable, of_type, specifier],
    )?;

    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &ast),
        Err(ObjectError::TypeError)
    ));
    assert!(ctx.take_pending_lisp_error().is_some());
    Ok(())
}

#[test]
fn accumulation_rejects_an_invalid_total_type() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let sum = symbol(&mut ctx, &runtime, "SUM")?;
    let into = symbol(&mut ctx, &runtime, "INTO")?;
    let total = symbol(&mut ctx, &runtime, "TOTAL")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let invalid = Word::fixnum(42);
    let ast = parse_loop(
        &mut ctx,
        &runtime,
        &[sum, Word::fixnum(1), into, total, of_type, invalid],
    )?;

    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &ast),
        Err(ObjectError::TypeError)
    ));
    assert!(ctx.take_pending_lisp_error().is_some());
    Ok(())
}

#[test]
fn typed_equals_then_and_numeric_defaults_match_type_specs() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let equals = symbol(&mut ctx, &runtime, "=")?;
    let then = symbol(&mut ctx, &runtime, "THEN")?;
    let to_word = symbol(&mut ctx, &runtime, "TO")?;
    let equals_variable = symbol(&mut ctx, &runtime, "EQUALS-VALUE")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let equals_then_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            equals_variable,
            fixnum,
            equals,
            Word::fixnum(1),
            then,
            Word::fixnum(2),
        ],
    )?;
    let equals_then_expansion = expand_loop_ast(&mut ctx, &runtime, &equals_then_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        equals_then_expansion,
        equals_variable,
        fixnum,
    )?;
    assert_eq!(
        initial_binding(&mut ctx, equals_then_expansion, equals_variable)?,
        Word::fixnum(0)
    );

    let float_variable = symbol(&mut ctx, &runtime, "FLOAT-VALUE")?;
    let float_type = symbol(&mut ctx, &runtime, "FLOAT")?;
    let float_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            float_variable,
            float_type,
            to_word,
            Word::fixnum(3),
        ],
    )?;
    assert!(matches!(
        float_ast.clauses.as_slice(),
        [LoopClause::For(ForClause {
            has_init: false,
            type_spec: Some(parsed_type),
            ..
        })] if *parsed_type == float_type
    ));
    let float_expansion = expand_loop_ast(&mut ctx, &runtime, &float_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        float_expansion,
        float_variable,
        float_type,
    )?;

    let truth_variable = symbol(&mut ctx, &runtime, "TRUTH-VALUE")?;
    let truth_type = symbol(&mut ctx, &runtime, "T")?;
    let truth_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            truth_variable,
            truth_type,
            to_word,
            Word::fixnum(3),
        ],
    )?;
    let truth_expansion = expand_loop_ast(&mut ctx, &runtime, &truth_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        truth_expansion,
        truth_variable,
        truth_type,
    )?;
    assert_eq!(
        initial_binding(&mut ctx, truth_expansion, truth_variable)?,
        Word::fixnum(0)
    );
    Ok(())
}

#[test]
fn typed_numeric_incompatible_defaults_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let to_word = symbol(&mut ctx, &runtime, "TO")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let nil_variable = symbol(&mut ctx, &runtime, "NIL-VALUE")?;
    let nil_type = symbol(&mut ctx, &runtime, "NIL")?;
    let nil_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, nil_variable, nil_type, to_word, Word::fixnum(3)],
    )?;
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &nil_ast),
        Err(ObjectError::TypeError)
    ));
    assert!(ctx.take_pending_lisp_error().is_some());

    let unsupported_for_range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(5), Word::fixnum(10)],
    )?;
    let unsupported_for_variable = symbol(&mut ctx, &runtime, "UNSUPPORTED-FOR-TYPE")?;
    let unsupported_for_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            unsupported_for_variable,
            of_type,
            unsupported_for_range,
            to_word,
            Word::fixnum(10),
        ],
    )?;
    assert!(matches!(
        expand_loop_ast(&mut ctx, &runtime, &unsupported_for_ast),
        Err(ObjectError::TypeError)
    ));
    assert!(ctx.take_pending_lisp_error().is_some());
    Ok(())
}

#[test]
fn typed_sequence_across_and_package_bindings_match_types() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let in_word = symbol(&mut ctx, &runtime, "IN")?;
    let on_word = symbol(&mut ctx, &runtime, "ON")?;
    let across_word = symbol(&mut ctx, &runtime, "ACROSS")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let being = symbol(&mut ctx, &runtime, "BEING")?;
    let each = symbol(&mut ctx, &runtime, "EACH")?;
    let symbol_word = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let of = symbol(&mut ctx, &runtime, "OF")?;
    let package = symbol(&mut ctx, &runtime, "PACKAGE")?;
    let sequence = symbol(&mut ctx, &runtime, "SEQUENCE")?;
    let vector = symbol(&mut ctx, &runtime, "VECTOR")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let sequence_variable = symbol(&mut ctx, &runtime, "SEQUENCE-VALUE")?;
    let sequence_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, sequence_variable, fixnum, in_word, sequence],
    )?;
    let sequence_expansion = expand_loop_ast(&mut ctx, &runtime, &sequence_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        sequence_expansion,
        sequence_variable,
        fixnum,
    )?;

    let on_variable = symbol(&mut ctx, &runtime, "ON-VALUE")?;
    let list_type = symbol(&mut ctx, &runtime, "LIST")?;
    let on_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, on_variable, of_type, list_type, on_word, sequence],
    )?;
    assert!(matches!(
        on_ast.clauses.as_slice(),
        [LoopClause::In {
            on: true,
            type_spec: Some(parsed_type),
            ..
        }] if *parsed_type == list_type
    ));
    let on_expansion = expand_loop_ast(&mut ctx, &runtime, &on_ast)?;
    assert_declares(&mut ctx, &runtime, on_expansion, list_type, on_variable)?;
    assert_eq!(
        initial_binding(&mut ctx, on_expansion, on_variable)?,
        sequence
    );

    let across_variable = symbol(&mut ctx, &runtime, "ACROSS-VALUE")?;
    let across_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, across_variable, fixnum, across_word, vector],
    )?;
    let across_expansion = expand_loop_ast(&mut ctx, &runtime, &across_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        across_expansion,
        across_variable,
        fixnum,
    )?;

    let package_variable = symbol(&mut ctx, &runtime, "PACKAGE-VALUE")?;
    let symbol_type = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let package_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word,
            package_variable,
            of_type,
            symbol_type,
            being,
            each,
            symbol_word,
            of,
            package,
        ],
    )?;
    let package_expansion = expand_loop_ast(&mut ctx, &runtime, &package_ast)?;
    assert_initial_binding_matches_type(
        &mut ctx,
        &runtime,
        package_expansion,
        package_variable,
        symbol_type,
    )?;
    assert_eq!(
        initial_binding(&mut ctx, package_expansion, package_variable)?,
        Word::NIL
    );
    Ok(())
}

#[test]
fn parses_and_expands_thereis_once() -> Result<(), ObjectError> {
    fn count_form(ctx: &ThreadContext, tree: Word, form: Word) -> Result<usize, ObjectError> {
        if tree == form {
            return Ok(1);
        }
        if !tree.is_cons() {
            return Ok(0);
        }
        Ok(count_form(ctx, ncl_object::car(ctx, tree)?, form)?
            + count_form(ctx, ncl_object::cdr(ctx, tree)?, form)?)
    }

    let (runtime, mut ctx) = fixture()?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let plus = symbol(&mut ctx, &runtime, "+")?;
    let form = list(&mut ctx, &runtime, &[plus, x, Word::fixnum(1)])?;
    let thereis = symbol(&mut ctx, &runtime, "THEREIS")?;
    let ast = parse_loop(&mut ctx, &runtime, &[thereis, form])?;
    assert!(matches!(ast.clauses.as_slice(), [LoopClause::Thereis(value)] if *value == form));

    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    assert_eq!(count_form(&ctx, expansion, form)?, 1);
    Ok(())
}

#[test]
fn parses_always_and_never_termination_clauses() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let form = symbol(&mut ctx, &runtime, "P")?;
    let always = symbol(&mut ctx, &runtime, "ALWAYS")?;
    let never = symbol(&mut ctx, &runtime, "NEVER")?;
    let ast = parse_loop(&mut ctx, &runtime, &[always, form, never, form])?;
    assert!(matches!(
        ast.clauses.as_slice(),
        [LoopClause::Always(first), LoopClause::Never(second)] if *first == form && *second == form
    ));
    Ok(())
}

#[test]
fn expansion_has_block_tagbody_and_lexical_bindings() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![
            LoopClause::With {
                variable: x,
                type_spec: None,
                has_init: true,
                init: Word::fixnum(1),
            },
            LoopClause::Do(vec![x]),
        ],
    };
    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    let block = elements(&mut ctx, expansion)?;
    assert_eq!(block[0], symbol(&mut ctx, &runtime, "BLOCK")?);
    let scope = elements(&mut ctx, block[2])?;
    assert_eq!(scope[0], symbol(&mut ctx, &runtime, "LET")?);
    let inner = elements(&mut ctx, scope[2])?;
    assert_eq!(inner[0], symbol(&mut ctx, &runtime, "BLOCK")?);
    let macrolet = elements(&mut ctx, inner[2])?;
    assert_eq!(macrolet[0], symbol(&mut ctx, &runtime, "MACROLET")?);
    let body = elements(&mut ctx, macrolet[2])?;
    assert_eq!(body[0], symbol(&mut ctx, &runtime, "PROGN")?);
    assert_eq!(
        elements(&mut ctx, body[1])?[0],
        symbol(&mut ctx, &runtime, "TAGBODY")?
    );
    Ok(())
}

#[test]
fn loop_finish_becomes_go_to_the_generated_end_tag() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let finish = symbol(&mut ctx, &runtime, "LOOP-FINISH")?;
    let call = list(&mut ctx, &runtime, &[finish])?;
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![LoopClause::Do(vec![call])],
    };
    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    let definition = find_form(&mut ctx, expansion, &|items| {
        items.len() == 3 && items.first() == Some(&finish)
    })?
    .ok_or(ObjectError::TypeError)?;
    let quoted = elements(&mut ctx, definition[2])?;
    let go = elements(&mut ctx, quoted[1])?;
    assert_eq!(go[0], symbol(&mut ctx, &runtime, "GO")?);
    let tagbody_operator = symbol(&mut ctx, &runtime, "TAGBODY")?;
    let tagbody = find_form(&mut ctx, expansion, &|items| {
        items.first() == Some(&tagbody_operator)
    })?
    .ok_or(ObjectError::TypeError)?;
    assert_eq!(tagbody.last(), Some(&go[1]));
    Ok(())
}

#[test]
fn parses_arithmetic_boundaries_and_equals_then() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let equals = symbol(&mut ctx, &runtime, "=")?;
    let then = symbol(&mut ctx, &runtime, "THEN")?;
    let ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, x, equals, Word::fixnum(1), then, Word::fixnum(2)],
    )?;
    assert!(matches!(ast.clauses[0], LoopClause::EqualsThen { .. }));
    Ok(())
}

#[test]
fn parses_list_and_vector_iteration_clauses() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let list = symbol(&mut ctx, &runtime, "LIST")?;
    let input = [
        symbol(&mut ctx, &runtime, "FOR")?,
        x,
        symbol(&mut ctx, &runtime, "IN")?,
        list,
        symbol(&mut ctx, &runtime, "BY")?,
        symbol(&mut ctx, &runtime, "NEXT")?,
        symbol(&mut ctx, &runtime, "FOR")?,
        symbol(&mut ctx, &runtime, "Y")?,
        symbol(&mut ctx, &runtime, "ON")?,
        list,
        symbol(&mut ctx, &runtime, "FOR")?,
        symbol(&mut ctx, &runtime, "Z")?,
        symbol(&mut ctx, &runtime, "ACROSS")?,
        symbol(&mut ctx, &runtime, "VECTOR")?,
    ];
    let ast = parse_loop(&mut ctx, &runtime, &input)?;
    assert!(matches!(ast.clauses[0], LoopClause::In { on: false, .. }));
    assert!(matches!(ast.clauses[1], LoopClause::In { on: true, .. }));
    assert!(matches!(ast.clauses[2], LoopClause::Across { .. }));
    assert_eq!(ast.clauses.len(), 3);
    Ok(())
}

#[test]
fn parses_hash_key_iteration_with_using_value() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let key = symbol(&mut ctx, &runtime, "KEY")?;
    let value = symbol(&mut ctx, &runtime, "VALUE")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let being = symbol(&mut ctx, &runtime, "BEING")?;
    let each = symbol(&mut ctx, &runtime, "EACH")?;
    let hash_key = symbol(&mut ctx, &runtime, "HASH-KEY")?;
    let hash_value = symbol(&mut ctx, &runtime, "HASH-VALUE")?;
    let of = symbol(&mut ctx, &runtime, "OF")?;
    let using_word = symbol(&mut ctx, &runtime, "USING")?;
    let using = list(&mut ctx, &runtime, &[hash_value, value])?;
    let ast = parse_loop(
        &mut ctx,
        &runtime,
        &[
            for_word, key, being, each, hash_key, of, table, using_word, using,
        ],
    )?;
    assert!(matches!(
        ast.clauses.as_slice(),
        [LoopClause::Hash(HashClause {
            variable,
            type_spec: None,
            kind: HashIterationKind::Key,
            table: parsed_table,
            using: Some((HashIterationKind::Value, parsed_value)),
        })] if *variable == key && *parsed_table == table && *parsed_value == value
    ));
    let the = symbol(&mut ctx, &runtime, "THE")?;
    let hash_values = symbol(&mut ctx, &runtime, "HASH-VALUES")?;
    let value_ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, value, being, the, hash_values, of, table],
    )?;
    assert!(matches!(
        value_ast.clauses.as_slice(),
        [LoopClause::Hash(HashClause {
            kind: HashIterationKind::Value,
            using: None,
            ..
        })]
    ));
    Ok(())
}

#[test]
fn hash_iteration_rejects_malformed_and_same_kind_using_clauses() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let key = symbol(&mut ctx, &runtime, "KEY")?;
    let value = symbol(&mut ctx, &runtime, "VALUE")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let being = symbol(&mut ctx, &runtime, "BEING")?;
    let hash_key = symbol(&mut ctx, &runtime, "HASH-KEY")?;
    let hash_value = symbol(&mut ctx, &runtime, "HASH-VALUE")?;
    let of = symbol(&mut ctx, &runtime, "OF")?;
    let using_word = symbol(&mut ctx, &runtime, "USING")?;
    let using_key = list(&mut ctx, &runtime, &[hash_key, value])?;

    assert_eq!(
        parse_loop(&mut ctx, &runtime, &[for_word, key, being, hash_key, table]),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        parse_loop(
            &mut ctx,
            &runtime,
            &[
                for_word, key, being, hash_key, of, table, using_word, using_key,
            ],
        ),
        Err(ObjectError::TypeError)
    );
    let using_value = list(&mut ctx, &runtime, &[hash_value, key])?;
    assert_eq!(
        parse_loop(
            &mut ctx,
            &runtime,
            &[
                for_word,
                value,
                being,
                hash_value,
                of,
                table,
                using_word,
                using_value,
            ],
        ),
        Err(ObjectError::TypeError)
    );
    Ok(())
}

struct PackageIterationCase {
    case_id: &'static str,
    article_name: &'static str,
    kind_name: &'static str,
    package_preposition: Option<&'static str>,
    expected_kind: PackageIterationKind,
    type_name: Option<&'static str>,
    following_for: bool,
}

fn assert_package_iteration_case(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    case: &PackageIterationCase,
) -> Result<(), ObjectError> {
    let for_word = symbol(ctx, runtime, "FOR")?;
    let variable = symbol(ctx, runtime, "SYMBOL")?;
    let status = symbol(ctx, runtime, "STATUS")?;
    let being = symbol(ctx, runtime, "BEING")?;
    let package = symbol(ctx, runtime, "PACKAGE")?;
    let equals = symbol(ctx, runtime, "=")?;
    let status_form = symbol(ctx, runtime, "STATUS-FORM")?;

    let mut input = vec![for_word, variable];
    let expected_type_spec = if let Some(type_name) = case.type_name {
        let type_spec = symbol(ctx, runtime, type_name)?;
        input.push(symbol(ctx, runtime, "OF-TYPE")?);
        input.push(type_spec);
        Some(type_spec)
    } else {
        None
    };
    input.extend([
        being,
        symbol(ctx, runtime, case.article_name)?,
        symbol(ctx, runtime, case.kind_name)?,
    ]);
    let expected_package = if let Some(preposition) = case.package_preposition {
        input.push(symbol(ctx, runtime, preposition)?);
        input.push(package);
        Some(package)
    } else {
        None
    };
    if case.following_for {
        input.extend([for_word, status, equals, status_form]);
    }

    let ast = parse_loop(ctx, runtime, &input)?;
    let LoopClause::Package(parsed) = &ast.clauses[0] else {
        panic!("{}: expected package iteration clause", case.case_id);
    };
    assert_eq!(parsed.kind, case.expected_kind, "{}", case.case_id);
    assert_eq!(parsed.package, expected_package, "{}", case.case_id);
    assert_eq!(parsed.type_spec, expected_type_spec, "{}", case.case_id);
    if case.following_for {
        assert!(matches!(
            ast.clauses.as_slice(),
            [
                LoopClause::Package(_),
                LoopClause::EqualsThen {
                    variable: parsed_status,
                    then: None,
                    ..
                }
            ] if *parsed_status == status
        ));
    } else {
        assert_eq!(ast.clauses.len(), 1, "{}", case.case_id);
    }
    Ok(())
}

#[test]
fn parses_symbol_package_iteration_aliases_and_following_for_binding() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let cases = [
        PackageIterationCase {
            case_id: "each-symbol-of",
            article_name: "EACH",
            kind_name: "SYMBOL",
            package_preposition: Some("OF"),
            expected_kind: PackageIterationKind::Symbols,
            type_name: None,
            following_for: true,
        },
        PackageIterationCase {
            case_id: "the-symbols-in",
            article_name: "THE",
            kind_name: "SYMBOLS",
            package_preposition: Some("IN"),
            expected_kind: PackageIterationKind::Symbols,
            type_name: None,
            following_for: false,
        },
        PackageIterationCase {
            case_id: "each-present-symbol-in",
            article_name: "EACH",
            kind_name: "PRESENT-SYMBOL",
            package_preposition: Some("IN"),
            expected_kind: PackageIterationKind::PresentSymbols,
            type_name: None,
            following_for: false,
        },
        PackageIterationCase {
            case_id: "the-present-symbols-default-package",
            article_name: "THE",
            kind_name: "PRESENT-SYMBOLS",
            package_preposition: None,
            expected_kind: PackageIterationKind::PresentSymbols,
            type_name: Some("INTEGER"),
            following_for: false,
        },
        PackageIterationCase {
            case_id: "each-external-symbol-in",
            article_name: "EACH",
            kind_name: "EXTERNAL-SYMBOL",
            package_preposition: Some("IN"),
            expected_kind: PackageIterationKind::ExternalSymbols,
            type_name: None,
            following_for: false,
        },
        PackageIterationCase {
            case_id: "the-external-symbols-of",
            article_name: "THE",
            kind_name: "EXTERNAL-SYMBOLS",
            package_preposition: Some("OF"),
            expected_kind: PackageIterationKind::ExternalSymbols,
            type_name: None,
            following_for: false,
        },
    ];
    for case in cases {
        assert_package_iteration_case(&mut ctx, &runtime, &case)?;
    }
    Ok(())
}

#[test]
fn unsupported_package_iteration_reports_the_clause() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let input = [
        symbol(&mut ctx, &runtime, "FOR")?,
        symbol(&mut ctx, &runtime, "SYMBOL")?,
        symbol(&mut ctx, &runtime, "BEING")?,
        symbol(&mut ctx, &runtime, "THE")?,
        symbol(&mut ctx, &runtime, "WIDGETS")?,
    ];
    assert_eq!(
        parse_loop(&mut ctx, &runtime, &input),
        Err(ObjectError::TypeError)
    );
    let Some(ncl_object::LispError::SimpleError { format_control, .. }) =
        ctx.take_pending_lisp_error()
    else {
        panic!("unsupported clause should set a simple error");
    };
    let message = (0..ncl_object::string_length(&ctx, format_control)?)
        .map(|index| ncl_object::string_ref(&ctx, format_control, index))
        .collect::<std::result::Result<String, _>>()?;
    assert!(message.contains("BEING THE WIDGETS"));
    Ok(())
}

#[test]
fn expands_hash_iteration_over_a_snapshot_of_the_table() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let key = symbol(&mut ctx, &runtime, "KEY")?;
    let value = symbol(&mut ctx, &runtime, "VALUE")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let type_spec = symbol(&mut ctx, &runtime, "T")?;
    let do_form = list(&mut ctx, &runtime, &[key, value])?;
    let expansion = expand_loop_ast(
        &mut ctx,
        &runtime,
        &LoopAst {
            name: None,
            simple_body: None,
            clauses: vec![
                LoopClause::Hash(HashClause {
                    variable: key,
                    type_spec: Some(type_spec),
                    kind: HashIterationKind::Key,
                    table,
                    using: Some((HashIterationKind::Value, value)),
                }),
                LoopClause::Do(vec![do_form]),
            ],
        },
    )?;
    let maphash = symbol(&mut ctx, &runtime, "MAPHASH")?;
    let walk = find_form(&mut ctx, expansion, &|items| {
        items.first() == Some(&maphash)
    })?
    .ok_or(ObjectError::TypeError)?;
    assert_eq!(walk[2], table);
    assert_declares(&mut ctx, &runtime, expansion, type_spec, key)?;
    assert!(contains_form(&mut ctx, expansion, &[key, value])?);
    Ok(())
}

struct PackageExpansionCase {
    case_id: &'static str,
    kind: PackageIterationKind,
    mode_name: &'static str,
    package_name: Option<&'static str>,
    type_name: Option<&'static str>,
}

fn assert_package_expansion_case(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    case: &PackageExpansionCase,
) -> Result<(), ObjectError> {
    let variable = symbol(ctx, runtime, "SYMBOL")?;
    let package = case
        .package_name
        .map(|name| symbol(ctx, runtime, name))
        .transpose()?;
    let type_spec = case
        .type_name
        .map(|name| symbol(ctx, runtime, name))
        .transpose()?;
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![LoopClause::Package(PackageClause {
            variable,
            type_spec,
            kind: case.kind,
            package,
        })],
    };
    let expansion = expand_loop_ast(ctx, runtime, &ast)?;
    let block = elements(ctx, expansion)?;
    assert_eq!(
        block[0],
        symbol(ctx, runtime, "BLOCK")?,
        "{}: loop block",
        case.case_id
    );
    let iterator = symbol(ctx, runtime, "NCL-EXT::%PACKAGE-ITERATION-SYMBOLS")?;
    let mode = symbol(ctx, runtime, case.mode_name)?;
    let package = match package {
        Some(package) => package,
        None => symbol(ctx, runtime, "COMMON-LISP::*PACKAGE*")?,
    };
    assert!(
        contains_form(ctx, expansion, &[iterator, mode, package])?,
        "{}: iterator call",
        case.case_id
    );
    if let Some(type_spec) = type_spec {
        assert_declares(ctx, runtime, expansion, type_spec, variable)?;
    }
    Ok(())
}

#[test]
fn package_iteration_expansion_covers_modes_packages_and_declarations() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let cases = [
        PackageExpansionCase {
            case_id: "symbols-explicit-package",
            kind: PackageIterationKind::Symbols,
            mode_name: "KEYWORD::SYMBOLS",
            package_name: Some("EXPANSION-PACKAGE"),
            type_name: None,
        },
        PackageExpansionCase {
            case_id: "present-symbols-default-package",
            kind: PackageIterationKind::PresentSymbols,
            mode_name: "KEYWORD::PRESENT",
            package_name: None,
            type_name: Some("INTEGER"),
        },
        PackageExpansionCase {
            case_id: "external-symbols-explicit-package",
            kind: PackageIterationKind::ExternalSymbols,
            mode_name: "KEYWORD::EXTERNAL",
            package_name: Some("EXPANSION-PACKAGE"),
            type_name: Some("INTEGER"),
        },
    ];
    for case in cases {
        assert_package_expansion_case(&mut ctx, &runtime, &case)?;
    }
    Ok(())
}

#[test]
fn equals_then_expansion_uses_then_or_initial_value_for_updates() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let status = symbol(&mut ctx, &runtime, "STATUS")?;
    let init = Word::fixnum(17);
    let step = Word::fixnum(29);
    for (case_id, then) in [("then-omitted", None), ("then-present", Some(step))] {
        let expansion = expand_loop_ast(
            &mut ctx,
            &runtime,
            &LoopAst {
                name: None,
                simple_body: None,
                clauses: vec![LoopClause::EqualsThen {
                    variable: status,
                    type_spec: None,
                    init,
                    then,
                }],
            },
        )?;
        let setq = symbol(&mut ctx, &runtime, "SETQ")?;
        let choose = symbol(&mut ctx, &runtime, "IF")?;
        assert!(
            contains_form(&mut ctx, expansion, &[setq, status, init])?,
            "{case_id}: initial value"
        );
        let branch = find_form(&mut ctx, expansion, &|items| items.first() == Some(&choose))?;
        assert_eq!(
            branch.is_some(),
            then.is_some(),
            "{case_id}: first-pass test"
        );
        if then.is_some() {
            assert!(
                contains_form(&mut ctx, expansion, &[setq, status, step])?,
                "{case_id}: later value"
            );
        }
    }
    Ok(())
}

#[test]
fn package_iteration_parser_rejects_malformed_and_unknown_clauses() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let variable = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let being = symbol(&mut ctx, &runtime, "BEING")?;
    let the = symbol(&mut ctx, &runtime, "THE")?;
    let symbols = symbol(&mut ctx, &runtime, "SYMBOLS")?;
    let in_word = symbol(&mut ctx, &runtime, "IN")?;
    let of_word = symbol(&mut ctx, &runtime, "OF")?;
    let package = symbol(&mut ctx, &runtime, "PACKAGE")?;

    let malformed = [
        ("missing article", vec![for_word, variable, being, symbols]),
        ("missing kind", vec![for_word, variable, being, the]),
        (
            "non-symbol kind",
            vec![for_word, variable, being, the, Word::fixnum(1)],
        ),
        (
            "non-symbol variable",
            vec![for_word, Word::fixnum(1), being, the, symbols],
        ),
        (
            "missing IN package",
            vec![for_word, variable, being, the, symbols, in_word],
        ),
        (
            "missing OF package",
            vec![for_word, variable, being, the, symbols, of_word],
        ),
    ];
    for (case_id, input) in malformed {
        assert_eq!(
            parse_loop(&mut ctx, &runtime, &input),
            Err(ObjectError::TypeError),
            "{case_id}"
        );
        assert!(
            ctx.take_pending_lisp_error().is_none(),
            "{case_id}: malformed input has no unsupported-clause diagnostic"
        );
    }

    let widgets = symbol(&mut ctx, &runtime, "WIDGETS")?;
    let continuation = [
        for_word, variable, being, the, symbols, in_word, package, widgets,
    ];
    assert_eq!(
        parse_loop(&mut ctx, &runtime, &continuation),
        Err(ObjectError::TypeError)
    );
    let Some(ncl_object::LispError::SimpleError { format_control, .. }) =
        ctx.take_pending_lisp_error()
    else {
        panic!("unknown continuation should set a simple error");
    };
    let message = (0..ncl_object::string_length(&ctx, format_control)?)
        .map(|index| ncl_object::string_ref(&ctx, format_control, index))
        .collect::<std::result::Result<String, _>>()?;
    assert_eq!(message, "Unsupported LOOP clause: WIDGETS");
    Ok(())
}

#[test]
fn package_iteration_expansion_propagates_heap_capacity_failures() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let variable = symbol(&mut ctx, &runtime, "SYMBOL")?;
    let mut roots = vec![Word::NIL; 1_024];
    roots[0] = variable;
    let result = ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let mut next_root = 1;
        for words in [65_536, 4_096, 256, 16, 1] {
            loop {
                if next_root == roots.len() {
                    return Err(ObjectError::Layout);
                }
                match ncl_object::allocate(ctx, &runtime, 0x7f, words) {
                    Ok(value) => {
                        roots[next_root] = value;
                        next_root += 1;
                    }
                    Err(error) => {
                        if format!("{error:?}") != "Storage(CapacityExceeded)" {
                            return Err(error);
                        }
                        break;
                    }
                }
            }
        }
        expand_loop_ast(
            ctx,
            &runtime,
            &LoopAst {
                name: None,
                simple_body: None,
                clauses: vec![LoopClause::Package(PackageClause {
                    variable: roots[0],
                    type_spec: None,
                    kind: PackageIterationKind::Symbols,
                    package: Some(Word::NIL),
                })],
            },
        )
    });
    assert!(
        matches!(
            &result,
            Err(ObjectError::Storage(error)) if format!("{error:?}") == "CapacityExceeded"
        ),
        "unexpected capacity expansion result: {result:?}"
    );
    Ok(())
}

#[test]
fn hash_iteration_binding_one_name_twice_signals_program_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    ncl_conditions::register(&runtime, &mut ctx)?;
    let key = symbol(&mut ctx, &runtime, "KEY")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![LoopClause::Hash(HashClause {
            variable: key,
            type_spec: None,
            kind: HashIterationKind::Key,
            table,
            using: Some((HashIterationKind::Value, key)),
        })],
    };
    assert_eq!(
        expand_loop_ast(&mut ctx, &runtime, &ast),
        Err(ObjectError::TypeError)
    );
    let condition = ctx.take_pending_condition().ok_or(ObjectError::Layout)?;
    let class =
        ncl_conditions::condition_class_of(&ctx, condition).map_err(|_| ObjectError::Layout)?;
    assert_eq!(
        Some(class),
        ncl_conditions::condition_class(&mut ctx, &runtime, "PROGRAM-ERROR")
    );
    Ok(())
}

#[test]
fn hash_iteration_accepts_several_drivers() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let key = symbol(&mut ctx, &runtime, "KEY")?;
    let value = symbol(&mut ctx, &runtime, "VALUE")?;
    let table = symbol(&mut ctx, &runtime, "TABLE")?;
    let ast = LoopAst {
        name: None,
        simple_body: None,
        clauses: vec![
            LoopClause::Hash(HashClause {
                variable: key,
                type_spec: None,
                kind: HashIterationKind::Key,
                table,
                using: None,
            }),
            LoopClause::Hash(HashClause {
                variable: value,
                type_spec: None,
                kind: HashIterationKind::Value,
                table,
                using: None,
            }),
        ],
    };
    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    assert_eq!(
        elements(&mut ctx, expansion)?[0],
        symbol(&mut ctx, &runtime, "BLOCK")?
    );
    Ok(())
}

#[test]
fn untyped_with_without_initializer_binds_nil() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let with = symbol(&mut ctx, &runtime, "WITH")?;
    let variable = symbol(&mut ctx, &runtime, "WITH-VARIABLE")?;
    let ast = parse_loop(&mut ctx, &runtime, &[with, variable])?;
    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    assert_eq!(initial_binding(&mut ctx, expansion, variable)?, Word::NIL);
    Ok(())
}

#[test]
fn mixed_compound_and_atomic_loop_body_is_not_simple() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let print = symbol(&mut ctx, &runtime, "PRINT")?;
    let variable = symbol(&mut ctx, &runtime, "X")?;
    let while_word = symbol(&mut ctx, &runtime, "WHILE")?;
    let greater = symbol(&mut ctx, &runtime, ">")?;
    let body = list(&mut ctx, &runtime, &[print, variable])?;
    let condition = list(&mut ctx, &runtime, &[greater, variable, Word::fixnum(3)])?;
    assert!(parse_loop(&mut ctx, &runtime, &[body, while_word, condition]).is_err());
    Ok(())
}

fn pending_message(ctx: &mut ThreadContext) -> Result<String, ObjectError> {
    let Some(ncl_object::LispError::SimpleError { format_control, .. }) =
        ctx.take_pending_lisp_error()
    else {
        return Err(ObjectError::Layout);
    };
    (0..ncl_object::string_length(ctx, format_control)?)
        .map(|index| ncl_object::string_ref(ctx, format_control, index))
        .collect()
}

/// Which of `values` the type that `expansion` declares for `variable` holds.
fn admitted(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    expansion: Word,
    variable: Word,
    values: &[Word],
) -> Result<Vec<bool>, ObjectError> {
    let type_operator = symbol(ctx, runtime, "TYPE")?;
    let declared = find_form(ctx, expansion, &|items| {
        matches!(items, [operator, _, name] if *operator == type_operator && *name == variable)
    })?
    .and_then(|declaration| declaration.get(1).copied())
    .ok_or(ObjectError::TypeError)?;
    let specifier = ncl_types::parse_type_specifier(ctx, declared)?;
    values
        .iter()
        .map(|value| Ok(ncl_types::typep(ctx, runtime, *value, &specifier)?))
        .collect()
}

#[test]
fn an_assigned_variable_admits_nil_when_its_type_has_no_known_value() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let in_word = symbol(&mut ctx, &runtime, "IN")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let items = symbol(&mut ctx, &runtime, "ITEMS")?;
    let variable = symbol(&mut ctx, &runtime, "RANGED-VALUE")?;
    let range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(5), Word::fixnum(10)],
    )?;
    let ast = parse_loop(
        &mut ctx,
        &runtime,
        &[for_word, variable, of_type, range, in_word, items],
    )?;
    let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
    assert_eq!(initial_binding(&mut ctx, expansion, variable)?, Word::NIL);
    assert_eq!(
        admitted(
            &mut ctx,
            &runtime,
            expansion,
            variable,
            &[
                Word::NIL,
                Word::fixnum(4),
                Word::fixnum(5),
                Word::fixnum(10),
                Word::fixnum(11),
            ],
        )?,
        [true, false, true, true, false]
    );
    Ok(())
}

/// CLHS 6.1.3: a `SUM` or `COUNT` total starts at zero whatever its type is.
#[test]
fn a_typed_total_starts_at_zero() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let sum = symbol(&mut ctx, &runtime, "SUM")?;
    let into = symbol(&mut ctx, &runtime, "INTO")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let integer = symbol(&mut ctx, &runtime, "INTEGER")?;
    let fixnum = symbol(&mut ctx, &runtime, "FIXNUM")?;
    let total = symbol(&mut ctx, &runtime, "TOTAL")?;
    let range = list(
        &mut ctx,
        &runtime,
        &[integer, Word::fixnum(5), Word::fixnum(10)],
    )?;
    for (type_spec, expected) in [
        (fixnum, [true, true, true, true]),
        (range, [true, false, true, false]),
    ] {
        let ast = parse_loop(
            &mut ctx,
            &runtime,
            &[sum, Word::fixnum(5), into, total, of_type, type_spec],
        )?;
        let expansion = expand_loop_ast(&mut ctx, &runtime, &ast)?;
        assert_eq!(
            initial_binding(&mut ctx, expansion, total)?,
            Word::fixnum(0)
        );
        assert_eq!(
            admitted(
                &mut ctx,
                &runtime,
                expansion,
                total,
                &[
                    Word::fixnum(0),
                    Word::fixnum(4),
                    Word::fixnum(5),
                    Word::fixnum(11),
                ],
            )?,
            expected
        );
    }
    Ok(())
}

/// A `DEFTYPE` expander that returns the form it was asked to expand.
fn expand_to_itself(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut ncl_object::MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(0)
}

#[test]
fn a_type_that_expands_to_itself_is_invalid_in_every_clause() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let expander = runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(
            BuiltinPackage::NclTest,
            BuiltinName::new("EXPAND-TO-ITSELF"),
        ),
        BuiltinImplementation::direct(
            Builtin {
                lambda_list: LambdaList::fixed(&[FORM]),
                convention: BuiltinConvention::Direct(ncl_object::Arity::exact(1)),
            },
            expand_to_itself,
        ),
    )?;
    let endless = symbol(&mut ctx, &runtime, "ENDLESS")?;
    let property = symbol(&mut ctx, &runtime, "NCL::DEFTYPE-EXPANDER")?;
    let plist = list(&mut ctx, &runtime, &[property, expander.as_word()])?;
    ncl_object::set_symbol_plist(&mut ctx, endless, plist)?;

    let for_word = symbol(&mut ctx, &runtime, "FOR")?;
    let with_word = symbol(&mut ctx, &runtime, "WITH")?;
    let sum = symbol(&mut ctx, &runtime, "SUM")?;
    let into = symbol(&mut ctx, &runtime, "INTO")?;
    let of_type = symbol(&mut ctx, &runtime, "OF-TYPE")?;
    let in_word = symbol(&mut ctx, &runtime, "IN")?;
    let to_word = symbol(&mut ctx, &runtime, "TO")?;
    let x = symbol(&mut ctx, &runtime, "X")?;
    let one = Word::fixnum(1);
    let clauses: [&[Word]; 4] = [
        &[with_word, x, of_type, endless],
        &[for_word, x, of_type, endless, in_word, Word::NIL],
        &[for_word, x, of_type, endless, to_word, one],
        &[sum, one, into, x, of_type, endless],
    ];
    for clause in clauses {
        let ast = parse_loop(&mut ctx, &runtime, clause)?;
        assert_eq!(
            expand_loop_ast(&mut ctx, &runtime, &ast),
            Err(ObjectError::TypeError),
            "{clause:?}"
        );
        assert_eq!(
            pending_message(&mut ctx)?,
            "Invalid LOOP type specifier",
            "{clause:?}"
        );
    }
    Ok(())
}
