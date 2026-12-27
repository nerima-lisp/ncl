use ncl_object::{BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word};

fn call(runtime: &Runtime, ctx: &mut ThreadContext, name: &str, args: &[Word]) -> Result<Word, ObjectError> {
    let function = ["COMMON-LISP", "NCL-MOP", "NCL-EXT"].iter()
        .find_map(|package| runtime.function(ctx, package, name))
        .ok_or(ObjectError::Layout)?;
    let implementation = runtime.builtin_implementation(ctx, FunctionObject::try_from(function)?).ok_or(ObjectError::Layout)?;
    (implementation.function)(ctx, runtime, &BuiltinArgs::new(args), &mut MultipleValues::new())
}

#[test]
fn generic_registration_rejects_invalid_names_and_arguments() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_clos::register(&runtime, &mut ctx)?;
    let package = runtime.find_package(&ctx, "COMMON-LISP").ok_or(ObjectError::Layout)?;
    let missing = Package::from_word(package).intern(&mut ctx, &runtime, "NCL-GENERIC-MISSING-FUNCTION")?.0;
    let macro_name = Package::from_word(package).intern(&mut ctx, &runtime, "DEFCLASS")?.0;
    for name in ["%CLOS-DEFINE-GENERIC", "%CLOS-REDEFINE-GENERIC"] {
        for value in [Word::fixnum(5), missing, macro_name] {
            assert!(call(&runtime, &mut ctx, name, &[value, Word::NIL]).is_err(), "{name}");
            let _ = ctx.take_pending_lisp_error();
        }
    }
    assert_eq!(call(&runtime, &mut ctx, "%CLOS-DISPATCH", &[missing, Word::fixnum(5)]), Err(ObjectError::TypeError));
    for arguments in [
        [missing, Word::NIL, Word::fixnum(5)],
        [Word::fixnum(5), Word::NIL, Word::fixnum(5)],
    ] {
        assert!(call(&runtime, &mut ctx, "%CLOS-ADD-METHOD", &arguments).is_err());
    }
    Ok(())
}
