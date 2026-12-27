//! Generic registration and dispatch input boundaries.

use ncl_object::{
    BuiltinArgs, FunctionObject, Handle, Local, MultipleValues, ObjectError, Package, Runtime,
    Scope, ThreadContext, Word,
};

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    args: &[Word],
) -> Result<Word, ObjectError> {
    let function = ["COMMON-LISP", "NCL-MOP", "NCL-EXT"]
        .iter()
        .find_map(|package| runtime.function(ctx, package, name))
        .ok_or(ObjectError::Layout)?;
    let implementation = runtime
        .builtin_implementation(ctx, FunctionObject::try_from(function)?)
        .ok_or(ObjectError::Layout)?;
    (implementation.function)(
        ctx,
        runtime,
        &BuiltinArgs::new(args),
        &mut MultipleValues::new(),
    )
}

#[test]
fn add_method_registers_an_existing_ordinary_function() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let mut scope = Scope::new(&mut ctx);
    let name = scope.intern(&runtime, "COMMON-LISP", "NCL-ORDINARY-FUNCTION-FOR-METHOD")?;
    let function = runtime
        .function(scope.context_mut(), "COMMON-LISP", "CLASS-OF")
        .ok_or(ObjectError::Layout)?;
    let function: Handle<'_, Word> = scope.root(Local::from_word(function));
    let name_word = scope.get(name).as_word();
    let function_word = scope.get(function).as_word();
    scope.context_mut().write_object_slot(
        name_word,
        ncl_object::symbol_offset::FUNCTION,
        function_word,
    )?;
    assert_eq!(
        call(
            &runtime,
            scope.context_mut(),
            "%CLOS-GENERIC-FUNCTION-REGISTERED-P",
            &[name_word]
        )?,
        Word::NIL
    );
    let name_word = scope.get(name).as_word();
    let function_word = scope.get(function).as_word();
    call(
        &runtime,
        scope.context_mut(),
        "%CLOS-ADD-METHOD",
        &[name_word, Word::NIL, function_word],
    )?;
    let name_word = scope.get(name).as_word();
    assert_ne!(
        call(
            &runtime,
            scope.context_mut(),
            "%CLOS-GENERIC-FUNCTION-REGISTERED-P",
            &[name_word]
        )?,
        Word::NIL
    );
    Ok(())
}

#[test]
fn generic_registration_rejects_invalid_names_and_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let missing = Package::from_word(package)
        .intern(&mut ctx, &runtime, "NCL-GENERIC-MISSING-FUNCTION")?
        .0;
    let macro_name = Package::from_word(package)
        .intern(&mut ctx, &runtime, "DEFCLASS")?
        .0;
    ncl_object::set_symbol_macro(&mut ctx, macro_name, true)?;
    assert!(ncl_object::symbol_is_macro(&ctx, macro_name)?);
    for name in ["%CLOS-DEFINE-GENERIC", "%CLOS-REDEFINE-GENERIC"] {
        for value in [Word::fixnum(5), missing, macro_name] {
            assert!(
                call(&runtime, &mut ctx, name, &[value, Word::NIL]).is_err(),
                "{name} with {value:?}"
            );
            let _ = ctx.take_pending_lisp_error();
        }
    }
    assert_eq!(
        call(
            &runtime,
            &mut ctx,
            "%CLOS-DISPATCH",
            &[missing, Word::fixnum(5)]
        ),
        Err(ObjectError::TypeError)
    );
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "CLASS-OF")
        .ok_or(ObjectError::Layout)?;
    for arguments in [
        [missing, Word::NIL, function],
        [Word::fixnum(5), Word::NIL, function],
        [missing, Word::NIL, Word::fixnum(5)],
    ] {
        assert!(call(&runtime, &mut ctx, "%CLOS-ADD-METHOD", &arguments).is_err());
    }
    let improper = ncl_object::make_cons(&mut ctx, &runtime, Word::NIL, Word::fixnum(5))?;
    assert!(
        call(
            &runtime,
            &mut ctx,
            "%CLOS-ADD-METHOD",
            &[missing, improper, function]
        )
        .is_err()
    );
    Ok(())
}
