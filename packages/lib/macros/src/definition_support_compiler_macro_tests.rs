use super::*;

#[test]
fn compiler_macro_function_stores_and_clears_independent_names() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "COMPILER-MACRO-TEST")?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let setf_name = list(&mut ctx, &runtime, &[setf, name])?;
    let name = ncl_object::HeapRootedWord::new(&ctx, name)?;
    let setf_name = ncl_object::HeapRootedWord::new(&ctx, setf_name)?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "GET")
        .ok_or(ObjectError::Layout)?;
    let function = ncl_object::HeapRootedWord::new(&ctx, function)?;
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    for setf_key in [false, true] {
        let key = if setf_key {
            setf_name.get()
        } else {
            name.get()
        };
        let words = [key, function.get()];
        assert_eq!(
            set_compiler_macro_function_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&words),
                &mut ncl_object::MultipleValues::new()
            )?,
            function.get()
        );
        let words = [if setf_key {
            setf_name.get()
        } else {
            name.get()
        }];
        assert_eq!(
            compiler_macro_function_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&words),
                &mut ncl_object::MultipleValues::new()
            )?,
            function.get()
        );
    }
    let words = [name.get(), Word::NIL];
    set_compiler_macro_function_builtin(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&words),
        &mut ncl_object::MultipleValues::new(),
    )?;
    let words = [name.get()];
    assert_eq!(
        compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&words),
            &mut ncl_object::MultipleValues::new()
        )?,
        Word::NIL
    );
    let words = [setf_name.get()];
    assert_eq!(
        compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&words),
            &mut ncl_object::MultipleValues::new()
        )?,
        function.get()
    );
    Ok(())
}

#[test]
fn compiler_macro_accessor_rejects_bad_inputs_and_expands_places() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "COMPILER-MACRO-PLACE-TEST")?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let malformed = list(&mut ctx, &runtime, &[setf])?;
    let invalid_base = list(&mut ctx, &runtime, &[setf, Word::fixnum(1)])?;
    let wrong_operator = list(&mut ctx, &runtime, &[name, name])?;
    let dotted = make_cons(&mut ctx, &runtime, setf, Word::fixnum(1))?;
    for key in [
        Word::fixnum(1),
        malformed,
        invalid_base,
        wrong_operator,
        dotted,
    ] {
        let words = [key];
        assert_eq!(
            compiler_macro_function_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&words),
                &mut ncl_object::MultipleValues::new()
            ),
            Err(ObjectError::TypeError)
        );
    }
    let words = [name, Word::fixnum(1)];
    assert_eq!(
        set_compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&words),
            &mut ncl_object::MultipleValues::new()
        ),
        Err(ObjectError::TypeError)
    );
    for words in [&[][..], &[name][..], &[Word::fixnum(1), Word::NIL][..]] {
        assert_eq!(
            set_compiler_macro_function_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(words),
                &mut ncl_object::MultipleValues::new()
            ),
            Err(ObjectError::TypeError)
        );
    }
    assert_eq!(
        compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[]),
            &mut ncl_object::MultipleValues::new()
        ),
        Err(ObjectError::TypeError)
    );
    let broken = symbol(&mut ctx, &runtime, "COMPILER-MACRO-BROKEN-PLIST")?;
    ctx.write_object_slot(broken, ncl_object::symbol_offset::PLIST, Word::fixnum(1))?;
    let words = [broken];
    assert_eq!(
        compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&words),
            &mut ncl_object::MultipleValues::new()
        ),
        Err(ObjectError::TypeError)
    );
    let words = [broken, Word::NIL];
    assert_eq!(
        set_compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&words),
            &mut ncl_object::MultipleValues::new()
        ),
        Err(ObjectError::TypeError)
    );
    let place = compiler_macro_function_place(&mut ctx, &runtime, &[name, Word::NIL])?;
    assert_eq!(place.temporary_variables.len(), 2);
    assert_eq!(place.value_forms, vec![name, Word::NIL]);
    assert!(matches!(
        compiler_macro_function_place(&mut ctx, &runtime, &[]),
        Err(ObjectError::TypeError)
    ));
    Ok(())
}

#[test]
fn compiler_macro_accessor_propagates_locked_package_errors() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = fixture()?;
    let name = symbol(&mut ctx, &runtime, "COMPILER-MACRO-LOCK-TEST")?;
    let setf = symbol(&mut ctx, &runtime, "SETF")?;
    let setf_name = list(&mut ctx, &runtime, &[setf, name])?;
    let ncl = runtime
        .find_package(&ctx, "NCL")
        .ok_or(ObjectError::Layout)?;
    let cl = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    ncl_object::Package::from_word(ncl).set_locked(&mut ctx, true)?;
    for key in [name, setf_name] {
        assert_eq!(
            compiler_macro_function_builtin(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(&[key]),
                &mut ncl_object::MultipleValues::new()
            ),
            Err(ObjectError::TypeError)
        );
    }
    ncl_object::Package::from_word(ncl).set_locked(&mut ctx, false)?;
    ncl_object::Package::from_word(cl).set_locked(&mut ctx, true)?;
    assert_eq!(
        compiler_macro_function_builtin(
            &mut ctx,
            &runtime,
            &BuiltinArgs::new(&[setf_name]),
            &mut ncl_object::MultipleValues::new()
        ),
        Err(ObjectError::TypeError)
    );
    ncl_object::Package::from_word(cl).set_locked(&mut ctx, false)?;
    Ok(())
}
