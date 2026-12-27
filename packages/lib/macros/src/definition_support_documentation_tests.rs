use super::super::documentation::{documentation_builtin, set_documentation_builtin};
use super::*;
use crate::form::list;
use ncl_object::{BuiltinArgs, MultipleValues, Package};

fn fixture() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, value: &str) -> Result<Word, ObjectError> {
    ncl_object::make_string(ctx, runtime, &value.chars().collect::<Vec<_>>())
}

fn call_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    documentation_builtin(
        ctx,
        runtime,
        &BuiltinArgs::new(arguments),
        &mut MultipleValues::new(),
    )
}

fn set_documentation(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    set_documentation_builtin(
        ctx,
        runtime,
        &BuiltinArgs::new(arguments),
        &mut MultipleValues::new(),
    )
}

#[test]
fn documentation_of_a_second_kind_keeps_the_first() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "SETF-DOC-KINDS")?;
    let function = symbol(&mut ctx, &runtime, "FUNCTION")?;
    let variable = symbol(&mut ctx, &runtime, "VARIABLE")?;
    let function_doc = string(&mut ctx, &runtime, "function docs")?;
    let variable_doc = string(&mut ctx, &runtime, "variable docs")?;
    set_documentation(&mut ctx, &runtime, &[name, function, function_doc])?;
    set_documentation(&mut ctx, &runtime, &[name, variable, variable_doc])?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, function])?,
        function_doc
    );
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, variable])?,
        variable_doc
    );
    Ok(())
}

#[test]
fn symbol_and_package_documentation_round_trip_with_type_checks() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "SETF-DOC-SYMBOL")?;
    let kind = symbol(&mut ctx, &runtime, "FUNCTION")?;
    let doc = string(&mut ctx, &runtime, "function docs")?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, kind])?,
        Word::NIL
    );
    assert_eq!(
        set_documentation(&mut ctx, &runtime, &[name, kind, doc])?,
        doc
    );
    assert_eq!(call_documentation(&mut ctx, &runtime, &[name, kind])?, doc);

    let updated = string(&mut ctx, &runtime, "updated docs")?;
    set_documentation(&mut ctx, &runtime, &[name, kind, updated])?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, kind])?,
        updated
    );
    set_documentation(&mut ctx, &runtime, &[name, kind, Word::NIL])?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, kind])?,
        Word::NIL
    );

    let documentation_key = symbol(&mut ctx, &runtime, "NCL::DOCUMENTATION")?;
    let malformed_table = ncl_object::make_cons(&mut ctx, &runtime, kind, Word::fixnum(7))?;
    super::super::set_property(&mut ctx, &runtime, name, documentation_key, malformed_table)?;
    assert!(matches!(
        set_documentation(&mut ctx, &runtime, &[name, kind, doc]),
        Err(ObjectError::TypeError)
    ));
    super::super::set_property(&mut ctx, &runtime, name, documentation_key, Word::fixnum(7))?;
    assert!(matches!(
        set_documentation(&mut ctx, &runtime, &[name, kind, doc]),
        Err(ObjectError::TypeError)
    ));

    let package_word = runtime.ensure_package(&mut ctx, "SETF-DOC-PACKAGE")?;
    let package_doc = string(&mut ctx, &runtime, "package docs")?;
    set_documentation(&mut ctx, &runtime, &[package_word, Word::TRUE, package_doc])?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[package_word, Word::TRUE])?,
        package_doc
    );
    assert!(matches!(
        call_documentation(&mut ctx, &runtime, &[package_word, kind]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        set_documentation(&mut ctx, &runtime, &[package_word, kind, package_doc]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        set_documentation(&mut ctx, &runtime, &[name, kind, Word::fixnum(1)]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        call_documentation(&mut ctx, &runtime, &[Word::fixnum(1), kind]),
        Err(ObjectError::TypeError)
    ));
    assert!(matches!(
        set_documentation(&mut ctx, &runtime, &[Word::fixnum(1), kind, doc]),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn setf_documentation_reads_short_and_long_definition_forms() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "SETF-DOC-FUNCTION")?;
    let definition_key = symbol(&mut ctx, &runtime, "NCL::DEFINITION")?;
    let setf_kind = symbol(&mut ctx, &runtime, "SETF")?;
    let setf_name = symbol(&mut ctx, &runtime, "SETF-DOC-FUNCTION")?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, setf_kind])?,
        Word::NIL
    );
    crate::register(&runtime, &mut ctx)?;
    let expander = runtime
        .function(&mut ctx, "COMMON-LISP", "GET-SETF-EXPANSION")
        .ok_or(ObjectError::UndefinedFunction)?;
    super::super::set_property(&mut ctx, &runtime, name, definition_key, expander)?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, setf_kind])?,
        Word::NIL
    );
    let no_doc_definition = list(&mut ctx, &runtime, &[setf_name])?;
    super::super::set_property(&mut ctx, &runtime, name, definition_key, no_doc_definition)?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, setf_kind])?,
        Word::NIL
    );
    let short_doc = string(&mut ctx, &runtime, "short definition docs")?;
    let short_definition = list(&mut ctx, &runtime, &[setf_name, short_doc])?;
    super::super::set_property(&mut ctx, &runtime, name, definition_key, short_definition)?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, setf_kind])?,
        short_doc
    );

    let non_string_doc = list(&mut ctx, &runtime, &[setf_name, Word::fixnum(17)])?;
    super::super::set_property(&mut ctx, &runtime, name, definition_key, non_string_doc)?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, setf_kind])?,
        Word::NIL
    );

    let long_doc = string(&mut ctx, &runtime, "long definition docs")?;
    for documentation in [long_doc, Word::NIL] {
        let long_definition = list(
            &mut ctx,
            &runtime,
            &[expander, documentation, Word::fixnum(1)],
        )?;
        super::super::set_property(&mut ctx, &runtime, name, definition_key, long_definition)?;
        assert_eq!(
            call_documentation(&mut ctx, &runtime, &[name, setf_kind])?,
            documentation
        );
    }
    Ok(())
}

#[test]
fn setting_documentation_keeps_its_name_and_value_across_allocations() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    ctx.set_strict_forwarding(true);
    // Interning the key under stress would tenure the arguments before they are used.
    symbol(&mut ctx, &runtime, "NCL::DOCUMENTATION")?;
    let mut roots = ncl_object::HeapRootedWords::default();
    for name in ["YOUNG-DOCUMENTED-SYMBOL", "FUNCTION"] {
        let word = symbol(&mut ctx, &runtime, name)?;
        roots.push(&ctx, word)?;
    }
    let word = string(&mut ctx, &runtime, "young docs")?;
    roots.push(&ctx, word)?;
    let [name, kind, documentation] = roots.as_slice() else {
        return Err(ObjectError::TypeError);
    };
    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_gc_stress(true);

    let result = set_documentation(
        &mut ctx,
        &runtime,
        &[name.get(), kind.get(), documentation.get()],
    )?;
    ctx.set_gc_stress(false);

    assert_eq!(result, documentation.get());
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name.get(), kind.get()])?,
        documentation.get()
    );
    Ok(())
}

#[test]
fn function_documentation_belongs_to_the_function_object() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    register_runtime_support(&mut ctx, &runtime)?;
    let get = runtime
        .function(&mut ctx, "COMMON-LISP", "GET")
        .ok_or(ObjectError::UndefinedFunction)?;
    let fdefinition = runtime
        .function(&mut ctx, "COMMON-LISP", "FDEFINITION")
        .ok_or(ObjectError::UndefinedFunction)?;
    let name = symbol(&mut ctx, &runtime, "GET")?;
    let kind = symbol(&mut ctx, &runtime, "FUNCTION")?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[get, Word::TRUE])?,
        Word::NIL
    );
    let doc = string(&mut ctx, &runtime, "get docs")?;
    set_documentation(&mut ctx, &runtime, &[get, Word::TRUE, doc])?;
    let other = string(&mut ctx, &runtime, "fdefinition docs")?;
    set_documentation(&mut ctx, &runtime, &[fdefinition, kind, other])?;
    for subject in [[get, Word::TRUE], [get, kind], [name, kind]] {
        assert_eq!(call_documentation(&mut ctx, &runtime, &subject)?, doc);
    }
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[fdefinition, Word::TRUE])?,
        other
    );
    Ok(())
}

#[test]
fn unsupported_subjects_record_the_datum_and_the_expected_type() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let kind = symbol(&mut ctx, &runtime, "FUNCTION")?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[Word::fixnum(1), kind]),
        Err(ObjectError::TypeError)
    );
    let Some(LispError::Condition(ncl_object::typed::ConditionErrorData::TypeError {
        datum,
        expected_type,
    })) = ctx.take_pending_lisp_error()
    else {
        return Err(ObjectError::Layout);
    };
    assert_eq!(datum, Word::fixnum(1));
    let expected = crate::form::elements(&mut ctx, expected_type)?;
    let or = symbol(&mut ctx, &runtime, "OR")?;
    assert_eq!(expected.first(), Some(&or));
    assert_eq!(expected.len(), 6);
    Ok(())
}

#[test]
fn missing_arguments_are_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "SETF-DOC-ARITY")?;
    let kind = symbol(&mut ctx, &runtime, "FUNCTION")?;
    for arguments in [&[][..], &[name][..]] {
        assert_eq!(
            call_documentation(&mut ctx, &runtime, arguments),
            Err(ObjectError::TypeError)
        );
    }
    for arguments in [&[][..], &[name][..], &[name, kind][..]] {
        assert_eq!(
            set_documentation(&mut ctx, &runtime, arguments),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn malformed_property_lists_are_not_read_as_missing_strings() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    register_runtime_support(&mut ctx, &runtime)?;
    let get = runtime
        .function(&mut ctx, "COMMON-LISP", "GET")
        .ok_or(ObjectError::UndefinedFunction)?;
    let doc = string(&mut ctx, &runtime, "docs")?;
    let name = symbol(&mut ctx, &runtime, "SETF-DOC-MALFORMED")?;
    let variable = symbol(&mut ctx, &runtime, "VARIABLE")?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let definition = symbol(&mut ctx, &runtime, "NCL::DEFINITION")?;
    let improper = ncl_object::make_cons(&mut ctx, &runtime, name, Word::fixnum(7))?;
    super::super::set_property(&mut ctx, &runtime, name, definition, improper)?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, setf]),
        Err(ObjectError::TypeError)
    );
    ncl_object::set_symbol_plist(&mut ctx, name, Word::fixnum(7))?;
    assert_eq!(
        call_documentation(&mut ctx, &runtime, &[name, variable]),
        Err(ObjectError::TypeError)
    );

    let holder = symbol(&mut ctx, &runtime, "NCL::OBJECT-DOCUMENTATION")?;
    ncl_object::set_symbol_plist(&mut ctx, holder, Word::fixnum(7))?;
    let function = symbol(&mut ctx, &runtime, "FUNCTION")?;
    let get_name = symbol(&mut ctx, &runtime, "GET")?;
    for subject in [get, get_name] {
        assert_eq!(
            call_documentation(&mut ctx, &runtime, &[subject, function]),
            Err(ObjectError::TypeError)
        );
        assert_eq!(
            set_documentation(&mut ctx, &runtime, &[subject, function, doc]),
            Err(ObjectError::TypeError)
        );
    }
    Ok(())
}

#[test]
fn a_locked_package_stops_the_lookup_of_its_symbols() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    register_runtime_support(&mut ctx, &runtime)?;
    let get = runtime
        .function(&mut ctx, "COMMON-LISP", "GET")
        .ok_or(ObjectError::UndefinedFunction)?;
    let doc = string(&mut ctx, &runtime, "docs")?;
    let name = symbol(&mut ctx, &runtime, "SETF-DOC-LOCKED")?;
    let variable = symbol(&mut ctx, &runtime, "VARIABLE")?;
    for (package, cases) in [
        ("NCL", [[name, variable], [get, Word::TRUE]]),
        (
            "COMMON-LISP",
            [[name, variable], [Word::fixnum(1), Word::TRUE]],
        ),
    ] {
        let package = Package::from_word(runtime.ensure_package(&mut ctx, package)?);
        package.set_locked(&mut ctx, true)?;
        for [subject, kind] in cases {
            assert_eq!(
                call_documentation(&mut ctx, &runtime, &[subject, kind]),
                Err(ObjectError::TypeError)
            );
            assert_eq!(
                set_documentation(&mut ctx, &runtime, &[subject, kind, doc]),
                Err(ObjectError::TypeError)
            );
        }
        assert_eq!(
            set_documentation(&mut ctx, &runtime, &[name, Word::TRUE, Word::fixnum(1)]),
            Err(ObjectError::TypeError)
        );
        package.set_locked(&mut ctx, false)?;
    }
    Ok(())
}
