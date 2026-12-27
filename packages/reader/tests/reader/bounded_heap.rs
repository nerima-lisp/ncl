use super::*;

#[test]
fn read_from_string_propagates_heap_exhaustion_while_reporting_invalid_options() {
    use ncl_object::{FunctionObject, HeapRootedWord, ObjectError};

    for case in ["index", "base", "float"] {
        let runtime = bounded_runtime();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        ncl_reader::register(&runtime, &mut ctx).unwrap();
        let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
        for name in [
            "INTEGER",
            "MEMBER",
            "SHORT-FLOAT",
            "SINGLE-FLOAT",
            "DOUBLE-FLOAT",
            "LONG-FLOAT",
        ] {
            Package::from_word(package)
                .intern(&mut ctx, &runtime, name)
                .unwrap();
        }
        let user = runtime.find_package(&ctx, "COMMON-LISP-USER").unwrap();
        set_common_lisp_value(&mut ctx, &runtime, "*PACKAGE*", user);
        if case == "base" {
            set_common_lisp_value(&mut ctx, &runtime, "*READ-BASE*", Word::fixnum(1));
        } else if case == "float" {
            set_common_lisp_value(&mut ctx, &runtime, "*READ-DEFAULT-FLOAT-FORMAT*", Word::NIL);
        }
        let function = runtime
            .function(&mut ctx, "COMMON-LISP", "READ-FROM-STRING")
            .unwrap();
        let function = HeapRootedWord::new(&ctx, function).unwrap();
        let input = make_string(&mut ctx, &runtime, &['1']).unwrap();
        let input = HeapRootedWord::new(&ctx, input).unwrap();
        let keyword = runtime.find_package(&ctx, "KEYWORD").unwrap();
        let start = Package::from_word(keyword)
            .intern(&mut ctx, &runtime, "START")
            .unwrap()
            .0;
        let start = HeapRootedWord::new(&ctx, start).unwrap();
        let roots = vec![Word::NIL; 1_024];
        ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
            assert!(fill_heap_with_rooted_objects(ctx, &runtime, roots)? > 1);
            let args = if case == "index" {
                vec![
                    input.get(),
                    Word::NIL,
                    Word::NIL,
                    start.get(),
                    Word::fixnum(-1),
                ]
            } else {
                vec![input.get()]
            };
            let error = runtime
                .call_builtin(ctx, FunctionObject::try_from(function.get())?, &args)
                .unwrap_err();
            assert_eq!(format!("{error:?}"), "Storage(CapacityExceeded)", "{case}");
            assert!(matches!(error, ObjectError::Storage(_)));
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn quoted_read_reports_allocation_failure_after_read_eval() {
    for intern_quote in [false, true] {
        let runtime = bounded_runtime();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        let mut evaluator_sentinel = ();
        register_eval_stub(
            &mut ctx,
            &runtime,
            &mut evaluator_sentinel,
            exhaust_heap_and_return_form,
        );
        let opts = standard(&runtime, &mut ctx);
        if intern_quote {
            let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
            Package::from_word(package)
                .intern(&mut ctx, &runtime, "QUOTE")
                .unwrap();
        }
        let error = read_from_string(&mut ctx, &runtime, "'#.41", &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
        ));
        assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
    }
}

#[test]
fn quoted_read_reports_allocation_failure_after_one_cons() {
    fn leave_one_allocation(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        args: &ncl_object::BuiltinArgs<'_>,
        values: &mut ncl_object::MultipleValues,
    ) -> Result<Word, ncl_object::ObjectError> {
        let form = args.required(0)?;
        let form = ncl_object::HeapRootedWord::new(ctx, form)?;
        exhaust_heap_and_return_form(ctx, runtime, args, values)?;
        let package = runtime.find_package(ctx, "COMMON-LISP").unwrap();
        let symbol = Package::from_word(package)
            .intern(ctx, runtime, "*READ-SUPPRESS*")?
            .0;
        let vector = ncl_object::symbol_value(ctx, symbol)?;
        for index in (0..1_024).rev() {
            if ncl_object::simple_vector_ref(ctx, vector, index)? != Word::NIL {
                ncl_object::simple_vector_set(ctx, vector, index, Word::NIL)?;
                break;
            }
        }
        ctx.collect(true)?;
        Ok(form.get())
    }

    let runtime = bounded_runtime();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    Package::from_word(package)
        .intern(&mut ctx, &runtime, "QUOTE")
        .unwrap();
    let mut evaluator_sentinel = ();
    register_eval_stub(
        &mut ctx,
        &runtime,
        &mut evaluator_sentinel,
        leave_one_allocation,
    );
    let opts = standard(&runtime, &mut ctx);
    let error = read_from_string(&mut ctx, &runtime, "'#.41", &opts).unwrap_err();
    assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
}

#[test]
fn an_array_literal_reports_heap_exhaustion_after_its_contents_are_read() {
    fn exhaust_heap_and_keep_contents(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        args: &ncl_object::BuiltinArgs<'_>,
        values: &mut ncl_object::MultipleValues,
    ) -> Result<Word, ncl_object::ObjectError> {
        let contents = ncl_object::HeapRootedWord::new(ctx, args.required(0)?)?;
        exhaust_heap_and_return_form(ctx, runtime, args, values)?;
        Ok(contents.get())
    }

    for text in ["#1a#.(1 2)", "#2a#.((1 2) (3 4))"] {
        let runtime = bounded_runtime();
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime).unwrap();
        let mut evaluator_sentinel = ();
        register_eval_stub(
            &mut ctx,
            &runtime,
            &mut evaluator_sentinel,
            exhaust_heap_and_keep_contents,
        );
        let opts = standard(&runtime, &mut ctx);
        let error = read_from_string(&mut ctx, &runtime, text, &opts).unwrap_err();
        assert_eq!(
            format!("{error:?}"),
            "Object(Storage(CapacityExceeded))",
            "{text}"
        );
    }
}

#[test]
fn bounded_heap_failure_propagates_from_read_eval_form() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_evaluation(ncl_reader::ReadEvaluation::Enabled);
    let mut roots = vec![opts.readtable().object().as_word()];
    roots.resize(1_024, Word::NIL);

    ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let root_count = fill_heap_with_rooted_objects(ctx, &runtime, roots)?;
        assert!(root_count > 1);
        opts.set_readtable(ncl_reader::Readtable::from_object(
            ncl_readtables::Readtable::from_word(
                *roots.first().ok_or(ncl_object::ObjectError::Layout)?,
            ),
        ));

        let error = read_from_string(ctx, &runtime, "#.(1)", &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
        ));
        assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
        Ok(())
    })
    .unwrap();
}

#[test]
fn bounded_heap_failure_propagates_from_read_eval_symbol_lookup() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut evaluator_sentinel = ();
    register_eval_stub(
        &mut ctx,
        &runtime,
        &mut evaluator_sentinel,
        set_read_base_to_form,
    );
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_evaluation(ncl_reader::ReadEvaluation::Enabled);
    let mut roots = vec![opts.readtable().object().as_word()];
    roots.resize(1_024, Word::NIL);

    ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let root_count = fill_heap_with_rooted_objects(ctx, &runtime, roots)?;
        assert!(root_count > 1);
        opts.set_readtable(ncl_reader::Readtable::from_object(
            ncl_readtables::Readtable::from_word(
                *roots.first().ok_or(ncl_object::ObjectError::Layout)?,
            ),
        ));

        let error = read_from_string(ctx, &runtime, "#.41", &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
        ));
        assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
        Ok(())
    })
    .unwrap();
}

#[test]
fn bounded_heap_failure_propagates_from_dynamic_read_eval_lookup() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_evaluation(ncl_reader::ReadEvaluation::Dynamic);
    let mut roots = vec![opts.readtable().object().as_word()];
    roots.resize(1_024, Word::NIL);

    ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let root_count = fill_heap_with_rooted_objects(ctx, &runtime, roots)?;
        assert!(root_count > 1);
        opts.set_readtable(ncl_reader::Readtable::from_object(
            ncl_readtables::Readtable::from_word(
                *roots.first().ok_or(ncl_object::ObjectError::Layout)?,
            ),
        ));

        let error = read_from_string(ctx, &runtime, "#.41", &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
        ));
        assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
        Ok(())
    })
    .unwrap();
}

#[test]
fn bounded_heap_failure_propagates_from_dynamic_read_suppression_lookup() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_suppression(ncl_reader::ReadSuppression::Dynamic);
    let mut roots = vec![opts.readtable().object().as_word()];
    roots.resize(1_024, Word::NIL);

    ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let root_count = fill_heap_with_rooted_objects(ctx, &runtime, roots)?;
        assert!(root_count > 1);
        opts.set_readtable(ncl_reader::Readtable::from_object(
            ncl_readtables::Readtable::from_word(
                *roots.first().ok_or(ncl_object::ObjectError::Layout)?,
            ),
        ));

        let error = read_from_string(ctx, &runtime, "41", &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
        ));
        assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
        Ok(())
    })
    .unwrap();
}

#[test]
fn bounded_heap_failure_propagates_from_suppression_lookup_in_read_eval() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_suppression(ncl_reader::ReadSuppression::Dynamic);
    let mut roots = vec![opts.readtable().object().as_word()];
    roots.resize(1_024, Word::NIL);

    ncl_object::with_rooted_slice(&mut ctx, &roots, |ctx, roots| {
        let root_count = fill_heap_with_rooted_objects(ctx, &runtime, roots)?;
        assert!(root_count > 1);
        opts.set_readtable(ncl_reader::Readtable::from_object(
            ncl_readtables::Readtable::from_word(
                *roots.first().ok_or(ncl_object::ObjectError::Layout)?,
            ),
        ));

        let error = read_from_string(ctx, &runtime, "#.41", &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
        ));
        assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
        Ok(())
    })
    .unwrap();
}

#[test]
fn bounded_heap_dynamic_read_suppression_refresh_succeeds_after_heap_exhaustion() {
    let runtime = bounded_runtime();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut evaluator_sentinel = ();
    register_eval_stub(
        &mut ctx,
        &runtime,
        &mut evaluator_sentinel,
        exhaust_heap_and_return_form,
    );
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_suppression(ncl_reader::ReadSuppression::Dynamic);
    opts.set_dynamic_read_suppression(false);

    assert!(matches!(
        read_from_string(&mut ctx, &runtime, "#.41", &opts),
        Ok(Some(value)) if value == Word::NIL
    ));
}

#[test]
fn bounded_heap_failure_propagates_from_dynamic_read_base_refresh() {
    let runtime = bounded_runtime();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut evaluator_sentinel = ();
    register_eval_stub(
        &mut ctx,
        &runtime,
        &mut evaluator_sentinel,
        exhaust_heap_and_return_form,
    );
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_base(ncl_reader::ReadBase::new(10).unwrap().dynamic());

    let error = read_from_string(&mut ctx, &runtime, "#.41", &opts).unwrap_err();
    assert!(matches!(
        error,
        ncl_reader::ReadError::Object(ncl_object::ObjectError::Storage(_))
    ));
    assert_eq!(format!("{error:?}"), "Object(Storage(CapacityExceeded))");
}

#[test]
fn dynamic_read_base_rejects_invalid_values_after_read_eval() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut evaluator_sentinel = ();
    register_eval_stub(
        &mut ctx,
        &runtime,
        &mut evaluator_sentinel,
        set_read_base_to_form,
    );
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_base(ncl_reader::ReadBase::new(10).unwrap().dynamic());

    for input in ["#.NIL", "#.-1", "#.1"] {
        let error = read_from_string(&mut ctx, &runtime, input, &opts).unwrap_err();
        assert!(matches!(
            error,
            ncl_reader::ReadError::Object(ncl_object::ObjectError::TypeError)
        ));
    }
}

#[test]
fn dynamic_read_base_refreshes_after_read_eval() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    let mut evaluator_sentinel = ();
    register_eval_stub(
        &mut ctx,
        &runtime,
        &mut evaluator_sentinel,
        set_read_base_to_form,
    );
    let mut opts = standard(&runtime, &mut ctx);
    opts.set_read_base(ncl_reader::ReadBase::new(10).unwrap().dynamic());

    let value = read_from_string(&mut ctx, &runtime, "(#.16 FF)", &opts)
        .unwrap()
        .unwrap();
    assert_eq!(classify(car(&ctx, value).unwrap()), ObjectRef::Fixnum(16));
    let second = cdr(&ctx, value).unwrap();
    assert_eq!(classify(car(&ctx, second).unwrap()), ObjectRef::Fixnum(255));
}
