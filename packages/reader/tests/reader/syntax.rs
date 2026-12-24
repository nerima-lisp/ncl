use super::*;

#[test]
fn reads_array_literals_with_rank_and_shape() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    for (input, dimensions) in [
        ("#0A42", vec![]),
        ("#1A(1 2 3)", vec![3]),
        ("#2A((1 2) (3 4))", vec![2, 2]),
        ("#3A(((1) (2)) ((3) (4)))", vec![2, 2, 1]),
    ] {
        let array = read_one(&runtime, &mut ctx, input);
        assert_eq!(
            ncl_object::array_dimensions(&ctx, array).unwrap(),
            dimensions,
            "{input}"
        );
    }
    for (input, length) in [("#1A(1 2 3)", 3), ("#1A()", 0)] {
        let vector = read_one(&runtime, &mut ctx, input);
        assert_eq!(
            ncl_object::simple_vector_length(&ctx, vector).unwrap(),
            length,
            "{input}"
        );
    }
    for input in ["#2A((1 2) (3 4))", "#2a(#(1 2) #(3 4))"] {
        let array = read_one(&runtime, &mut ctx, input);
        for (index, expected) in [1, 2, 3, 4].into_iter().enumerate() {
            assert_eq!(
                ncl_arrays::array_row_major_ref(&ctx, array, index).unwrap(),
                Word::fixnum(expected)
            );
        }
    }
    for input in ["#2a(#*01 #*10)", "#2a(\"ab\" \"cd\")"] {
        let array = read_one(&runtime, &mut ctx, input);
        assert_eq!(ncl_object::array_dimensions(&ctx, array).unwrap(), [2, 2]);
    }
    let empty = read_one(&runtime, &mut ctx, "#2a(() ())");
    assert_eq!(ncl_object::array_dimensions(&ctx, empty).unwrap(), [2, 0]);
    let array = read_one(&runtime, &mut ctx, "#0A(1 2)");
    let item = ncl_arrays::array_row_major_ref(&ctx, array, 0).unwrap();
    assert_eq!(car(&ctx, item).unwrap(), Word::fixnum(1));
    let opts = standard(&runtime, &mut ctx);
    for input in ["#A(1 2)", "#1A#0A42", "#1A(1 . 2)"] {
        assert!(
            matches!(
                read_from_string(&mut ctx, &runtime, input, &opts),
                Err(ncl_reader::ReadError::ArraySyntax)
            ),
            "{input}"
        );
    }
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#1A", &opts),
        Err(ncl_reader::ReadError::UnexpectedEof)
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#999999999999999999999999A()", &opts),
        Err(ncl_reader::ReadError::NumberOutOfRange)
    ));
    for input in ["#2A((1 2) (3))", "#2A((1 2) 3)", "#2A((1 . 2))", "#8A()"] {
        assert!(
            read_from_string(&mut ctx, &runtime, input, &opts).is_err(),
            "{input}"
        );
    }
    let mut suppressed = standard(&runtime, &mut ctx);
    suppressed.set_read_suppression(ncl_reader::ReadSuppression::Discard);
    assert_eq!(
        read_from_string(&mut ctx, &runtime, "#2a((1) (2 3))", &suppressed).unwrap(),
        Some(Word::NIL)
    );
    for input in ["#A(1 2)", "#999999999999999999999999A()"] {
        assert_eq!(
            read_from_string(&mut ctx, &runtime, input, &suppressed).unwrap(),
            Some(Word::NIL),
            "{input}"
        );
    }
}

#[test]
fn suppressed_dispatch_macros_consume_their_object_without_building_it() {
    use ncl_reader::CharSource;

    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut suppressed = standard(&runtime, &mut ctx);
    suppressed.set_read_suppression(ncl_reader::ReadSuppression::Discard);
    for input in [
        "#p\"a\"",
        "#P\"\"",
        "#s(nosuch :a 1)",
        "#b12",
        "#o9",
        "#xzz",
        "#dzz",
        "#36rzz!",
        "#\\NoSuchName",
        "#5#",
    ] {
        let mut source = ncl_reader::StringSource::new(input);
        assert_eq!(
            read(&mut ctx, &runtime, &mut source, &suppressed).unwrap(),
            Some(Word::NIL),
            "{input}"
        );
        assert_eq!(
            source.peek_char(&mut ctx, &runtime).unwrap(),
            None,
            "{input}"
        );
    }
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#p", &suppressed),
        Err(ncl_reader::ReadError::UnexpectedEof)
    ));
}

#[test]
fn rejects_incomplete_dispatch_literals() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);
    for input in ["#:", "#1=", "#P", "#|"] {
        assert!(
            matches!(
                read_from_string(&mut ctx, &runtime, input, &opts),
                Err(ncl_reader::ReadError::UnexpectedEof)
            ),
            "{input}"
        );
    }
    for input in ["#S", "#S()", "#S(42)"] {
        assert!(
            matches!(
                read_from_string(&mut ctx, &runtime, input, &opts),
                Err(ncl_reader::ReadError::StructureSyntax)
            ),
            "{input}"
        );
    }
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#P42", &opts),
        Err(ncl_reader::ReadError::PathnameSyntax)
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#\\", &opts),
        Err(ncl_reader::ReadError::InvalidCharacter)
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#\\Imaginary", &opts),
        Err(ncl_reader::ReadError::UnknownCharacterName(_))
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#1R1", &opts),
        Err(ncl_reader::ReadError::InvalidBase(1))
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#3Q", &opts),
        Err(ncl_reader::ReadError::InvalidNumber(_))
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#1#", &opts),
        Err(ncl_reader::ReadError::InvalidNumber(_))
    ));
    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#+", &opts),
        Err(ncl_reader::ReadError::InvalidFeatureExpression)
    ));
}

#[test]
fn reads_common_lisp_nil_as_the_empty_list() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let common = Package::from_word(runtime.find_package(&ctx, "COMMON-LISP").unwrap());
    let (nil, status) = common.intern(&mut ctx, &runtime, "NIL").unwrap();
    assert_eq!(status, ncl_object::package::FindStatus::External);
    assert_eq!(symbol_package(&ctx, nil), Ok(common.as_word()));

    assert_eq!(read_one(&runtime, &mut ctx, "NIL"), Word::NIL);
    assert_eq!(read_one(&runtime, &mut ctx, "CL:NIL"), Word::NIL);
    assert_eq!(read_one(&runtime, &mut ctx, "COMMON-LISP:NIL"), Word::NIL);

    let keyword = read_one(&runtime, &mut ctx, ":NIL");
    assert_ne!(keyword, Word::NIL);
    assert_eq!(
        symbol_package(&ctx, keyword).unwrap(),
        runtime.find_package(&ctx, "KEYWORD").unwrap()
    );

    let uninterned = read_one(&runtime, &mut ctx, "#:NIL");
    assert_ne!(uninterned, Word::NIL);
    assert_eq!(symbol_package(&ctx, uninterned), Ok(Word::NIL));

    let shadow_package = runtime.ensure_package(&mut ctx, "SHADOW-NIL").unwrap();
    let shadow = Package::from_word(shadow_package);
    let (shadow_nil, _) = shadow.intern(&mut ctx, &runtime, "NIL").unwrap();
    let shadow_name = symbol_name(&ctx, shadow_nil).unwrap();
    shadow.shadow(&mut ctx, &runtime, shadow_name).unwrap();
    shadow
        .use_package(&mut ctx, &runtime, common.as_word())
        .unwrap();
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_current_package("SHADOW-NIL").unwrap();
    let read_shadow_nil = read_from_string(&mut ctx, &runtime, "NIL", &opts)
        .unwrap()
        .unwrap();
    assert_eq!(read_shadow_nil, shadow_nil);
    assert_ne!(read_shadow_nil, Word::NIL);
}

#[test]
fn reads_radix_integers() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#xff")),
        ObjectRef::Fixnum(255)
    );
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#b101")),
        ObjectRef::Fixnum(5)
    );
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#o17")),
        ObjectRef::Fixnum(15)
    );
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#2r101")),
        ObjectRef::Fixnum(5)
    );
}

#[test]
fn reads_complex_literals() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let c = read_one(&runtime, &mut ctx, "#c(1 2)");
    assert!(matches!(classify_object(&ctx, c), ObjectRef::Complex(_)));
}

#[test]
fn reads_function_abbreviation() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let form = read_one(&runtime, &mut ctx, "#'car");
    let head = car(&ctx, form).unwrap();
    assert_eq!(name_of(&ctx, head), "FUNCTION");
}

#[test]
fn block_comments_are_skipped() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#| a comment |# 42")),
        ObjectRef::Fixnum(42)
    );
}

#[test]
fn feature_conditionals_select_forms() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    runtime.add_feature("MY-FEATURE");
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#+my-feature 1 2")),
        ObjectRef::Fixnum(1)
    );
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#-my-feature 1 2")),
        ObjectRef::Fixnum(2)
    );
    assert_eq!(
        classify(read_one(
            &runtime,
            &mut ctx,
            "#+ncl-reader-test-absent (ncl-reader-missing-package::value) 17"
        )),
        ObjectRef::Fixnum(17)
    );
    runtime.add_feature("NCL-READER-TEST-INNER");
    assert_eq!(
        classify(read_one(
            &runtime,
            &mut ctx,
            "#+ncl-reader-test-absent (progn #+(and ncl-reader-test-inner (not ncl-reader-test-absent)) (ncl-reader-missing-package::value) 17) 23"
        )),
        ObjectRef::Fixnum(23)
    );
    assert_eq!(
        classify(read_one(
            &runtime,
            &mut ctx,
            "#+ncl-reader-test-absent (progn (or #+ncl-reader-test-absent 500 #+ncl-reader-test-absent 3000)) 23"
        )),
        ObjectRef::Fixnum(23)
    );
}

#[test]
fn read_base_is_honoured() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_base(ncl_reader::ReadBase::new(16).unwrap());
    let mut source = ncl_reader::StringSource::new("ff");
    let word = read(&mut ctx, &runtime, &mut source, &opts)
        .unwrap()
        .unwrap();
    assert_eq!(classify(word), ObjectRef::Fixnum(255));
}

#[test]
fn reads_all_float_exponent_markers() -> Result<(), String> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();

    for token in [
        "1.31273e3",
        "1.31273s3",
        "1.31273f3",
        "1.31273d3",
        "1.31273l3",
    ] {
        let word = read_one(&runtime, &mut ctx, token);
        let ObjectRef::DoubleFloat(raw) = classify_object(&ctx, word) else {
            return Err(format!("expected a DoubleFloat object for {token}"));
        };
        let value =
            ncl_object::double_value(&ctx, ncl_object::DoubleFloat::from_word(raw)).unwrap();
        assert_eq!(value.to_bits(), 1312.73_f64.to_bits(), "{token}");
    }

    let mut opts = standard(&runtime, &mut ctx);
    opts.set_default_float_format(ncl_reader::FloatFormat::SingleFloat);
    let word = read_from_string(&mut ctx, &runtime, "1.5e0", &opts)
        .unwrap()
        .unwrap();
    let ObjectRef::DoubleFloat(raw) = classify_object(&ctx, word) else {
        return Err("expected a DoubleFloat object with the single-float default".into());
    };
    let value = ncl_object::double_value(&ctx, ncl_object::DoubleFloat::from_word(raw)).unwrap();
    assert_eq!(value.to_bits(), 1.5_f64.to_bits());
    Ok(())
}

#[test]
fn signed_float_exponent_and_missing_digits_are_handled() -> Result<(), String> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();

    let word = read_one(&runtime, &mut ctx, "1.0s-2");
    let ObjectRef::DoubleFloat(raw) = classify_object(&ctx, word) else {
        return Err("expected a DoubleFloat object for a signed exponent".into());
    };
    let value = ncl_object::double_value(&ctx, ncl_object::DoubleFloat::from_word(raw)).unwrap();
    assert_eq!(value.to_bits(), 0.01_f64.to_bits());

    let opts = standard(&runtime, &mut ctx);
    let error = read_from_string(&mut ctx, &runtime, "1.0s", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::InvalidNumber(_)));
    Ok(())
}

#[test]
fn unmatched_paren_is_an_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);
    let error = read_from_string(&mut ctx, &runtime, ")", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::UnmatchedRightParen));
}

#[test]
fn malformed_dotted_lists_report_missing_cdr_and_trailing_forms() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);

    let error = read_from_string(&mut ctx, &runtime, "(. item)", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::DotWithoutCdr));

    let error = read_from_string(&mut ctx, &runtime, "(item . #|ignored|#)", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::DotWithoutCdr));

    let error = read_from_string(&mut ctx, &runtime, "(item . tail extra)", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::UnmatchedRightParen));
}

#[test]
fn lists_propagate_reader_errors_from_elements_and_dotted_cdrs() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);

    let error = read_from_string(&mut ctx, &runtime, "(#q)", &opts).unwrap_err();
    assert!(matches!(
        error,
        ncl_reader::ReadError::UndefinedDispatchMacro('q')
    ));

    let error = read_from_string(&mut ctx, &runtime, "(item . #q)", &opts).unwrap_err();
    assert!(matches!(
        error,
        ncl_reader::ReadError::UndefinedDispatchMacro('q')
    ));
}

#[test]
fn dot_followed_by_a_constituent_is_read_as_a_token() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();

    assert_eq!(read_names(&runtime, &mut ctx, "(.item)"), vec![".ITEM"]);
}

#[test]
fn unterminated_list_reports_eof() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);

    let error = read_from_string(&mut ctx, &runtime, "(item", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::UnexpectedEof));
}

#[test]
fn eof_in_string_is_an_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);
    let error = read_from_string(&mut ctx, &runtime, "\"unterminated", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::UnexpectedEof));
}

#[test]
fn undefined_dispatch_is_an_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);
    let error = read_from_string(&mut ctx, &runtime, "#q", &opts).unwrap_err();
    assert!(matches!(
        error,
        ncl_reader::ReadError::UndefinedDispatchMacro('q')
    ));
}

#[test]
fn form_less_macros_before_a_closing_paren_leave_it_to_the_list() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    for (input, expected) in [
        ("(car #|x|#)", vec!["CAR"]),
        ("(car #| :inherited |# )", vec!["CAR"]),
        ("(car #|x|#\n)", vec!["CAR"]),
        ("(car #|x|# \t\n )", vec!["CAR"]),
        ("(car #|a|# #|b|#  #|c|# )", vec!["CAR"]),
        ("(car #|a|##|b|#)", vec!["CAR"]),
        ("(car #| a #| nested |# b |# )", vec!["CAR"]),
        ("(car #|x|# ; line comment\n )", vec!["CAR"]),
        ("(car #|x|# cdr )", vec!["CAR", "CDR"]),
        ("(#|x|# car )", vec!["CAR"]),
        ("(#|x|# )", vec![]),
        ("(car #+nil skipped )", vec!["CAR"]),
        ("(car #-(and) skipped )", vec!["CAR"]),
    ] {
        assert_eq!(read_names(&runtime, &mut ctx, input), expected, "{input:?}");
    }
}

#[test]
fn form_less_macros_at_the_end_of_input_keep_their_end_of_input_meaning() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);

    for input in ["(car #|x|#", "(car #|x|# ", "(car #|x|# ; trailing"] {
        let error = read_from_string(&mut ctx, &runtime, input, &opts).unwrap_err();
        assert!(
            matches!(error, ncl_reader::ReadError::UnexpectedEof),
            "{input:?}"
        );
    }
    for input in ["#|x|#", "#|x|# ", "#|a|# #|b|#\n"] {
        assert_eq!(
            read_from_string(&mut ctx, &runtime, input, &opts).unwrap(),
            None,
            "{input:?}"
        );
    }
    assert_eq!(
        classify(read_one(&runtime, &mut ctx, "#|x|# #|y|# 42")),
        classify(Word::fixnum(42))
    );

    let error = read_from_string(&mut ctx, &runtime, "(item . #|ignored|# )", &opts).unwrap_err();
    assert!(matches!(error, ncl_reader::ReadError::DotWithoutCdr));
}

#[test]
fn malformed_dispatch_syntax_is_rejected() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let opts = standard(&runtime, &mut ctx);
    for input in ["#+5 1", "#+(5) 1", "#+(frob) 1", "#+"] {
        assert!(
            matches!(
                read_from_string(&mut ctx, &runtime, input, &opts),
                Err(ncl_reader::ReadError::InvalidFeatureExpression)
            ),
            "{input}"
        );
    }
    for input in ["#", "#'", "#+(and)", "#-(or)", "#+(or)"] {
        assert!(
            matches!(
                read_from_string(&mut ctx, &runtime, input, &opts),
                Err(ncl_reader::ReadError::UnexpectedEof)
            ),
            "{input}"
        );
    }
    for input in [
        "#+(not . 1) 2",
        "#+(and . 1) 2",
        "#+(or . 1) 2",
        "#c1",
        "#c(1 2",
        "#r1",
        "#40r1",
        "#x",
        "#b2",
        "#:",
        "#\\",
        "#p1",
        "#=1",
        "#1#",
        "#<x>",
        "#)",
    ] {
        assert!(
            read_from_string(&mut ctx, &runtime, input, &opts).is_err(),
            "{input}"
        );
    }
    for (input, expected) in [("#x-1f", -31), ("#x+10", 16), ("(#b101)", 5)] {
        let word = read_one(&runtime, &mut ctx, input);
        let word = if word.is_cons() {
            car(&ctx, word).unwrap()
        } else {
            word
        };
        assert_eq!(word, Word::fixnum(expected), "{input}");
    }
}
