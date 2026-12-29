//! `COERCE` on vectors of every representation.

use ncl_arrays::{ArrayElementType, ArrayOptions, make_array};
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr,
    make_cons, make_double, make_simple_vector, set_symbol_plist,
};

fn call_coerce(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    object: Word,
    type_name: &str,
) -> Result<Word, ObjectError> {
    ncl_object::with_rooted_slice(ctx, &[object], |ctx, object| {
        let package = runtime
            .find_package(ctx, "COMMON-LISP")
            .ok_or(ObjectError::PackageConflict)?;
        let name = Package::from_word(package)
            .intern(ctx, runtime, type_name)?
            .0;
        let function = runtime
            .function(ctx, "COMMON-LISP", "COERCE")
            .and_then(|word| FunctionObject::try_from(word).ok())
            .ok_or(ObjectError::UndefinedFunction)?;
        let object = *object.first().ok_or(ObjectError::TypeError)?;
        runtime.call_builtin(ctx, function, &[object, name])
    })
}

fn runtime_with_coerce() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    ncl_types::register(&runtime, &mut ctx)?;
    ncl_types::builtins::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

#[test]
fn coerce_preserves_storage_failure_in_deftype_expansion() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_coerce()?;
    let cl = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    let name = Package::from_word(cl)
        .intern(&mut ctx, &runtime, "COERCE-ALLOC-TEST")?
        .0;
    let ncl = runtime.ensure_package(&mut ctx, "NCL")?;
    let property = Package::from_word(ncl)
        .intern(&mut ctx, &runtime, "DEFTYPE-EXPANDER")?
        .0;
    let value = make_cons(&mut ctx, &runtime, Word::TRUE, Word::NIL)?;
    let plist = make_cons(&mut ctx, &runtime, property, value)?;
    set_symbol_plist(&mut ctx, name, plist)?;

    ctx.thread_access().set_fail_allocation_after_for_test(0)?;
    let result = call_coerce(&runtime, &mut ctx, Word::fixnum(1), "COERCE-ALLOC-TEST");
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    assert!(matches!(result, Err(ObjectError::Storage(_))), "{result:?}");
    Ok(())
}

#[test]
fn a_filled_vector_converts_up_to_its_fill_pointer() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_coerce()?;
    let vector = make_array(
        &mut ctx,
        &runtime,
        &[3],
        ArrayOptions {
            element_type: ArrayElementType::T,
            initial_element: Word::fixnum(1),
            adjustable: false,
            fill_pointer: Some(2),
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )?;
    let list = call_coerce(&runtime, &mut ctx, vector, "LIST")?;
    assert_eq!(car(&ctx, list)?, Word::fixnum(1));
    assert_eq!(car(&ctx, cdr(&ctx, list)?)?, Word::fixnum(1));
    assert_eq!(cdr(&ctx, cdr(&ctx, list)?)?, Word::NIL);
    assert_eq!(
        call_coerce(&runtime, &mut ctx, Word::fixnum(0), "COMPLEX")?,
        Word::fixnum(0)
    );
    assert_eq!(
        call_coerce(&runtime, &mut ctx, Word::TRUE, "CHARACTER")?,
        Word::character(u32::from('T'))
    );
    Ok(())
}

#[test]
fn a_lambda_expression_needs_the_compiler() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_coerce()?;
    let package = runtime
        .find_package(&ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    let lambda = Package::from_word(package)
        .intern(&mut ctx, &runtime, "LAMBDA")?
        .0;
    let body = make_cons(&mut ctx, &runtime, Word::fixnum(10), Word::NIL)?;
    let rest = make_cons(&mut ctx, &runtime, Word::NIL, body)?;
    let form = make_cons(&mut ctx, &runtime, lambda, rest)?;
    assert_eq!(
        call_coerce(&runtime, &mut ctx, form, "FUNCTION"),
        Err(ObjectError::UndefinedFunction)
    );
    Ok(())
}

#[test]
fn coerce_reports_each_failed_allocation() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_coerce()?;
    let vector = make_simple_vector(&mut ctx, &runtime, &[Word::character(97); 2])?;
    let vector = HeapRootedWord::new(&ctx, vector)?;
    let list = make_cons(&mut ctx, &runtime, Word::character(97), Word::NIL)?;
    let list = HeapRootedWord::new(&ctx, list)?;
    let number = HeapRootedWord::new(&ctx, Word::fixnum(3))?;
    let double = make_double(&mut ctx, &runtime, 1.5)?;
    let double = HeapRootedWord::new(&ctx, double.into())?;
    for (object, type_name) in [
        (&vector, "LIST"),
        (&list, "VECTOR"),
        (&list, "STRING"),
        (&number, "FLOAT"),
        (&double, "COMPLEX"),
    ] {
        // The first call interns the type name.
        call_coerce(&runtime, &mut ctx, object.get(), type_name)?;
        let mut failures = 0;
        loop {
            ctx.thread_access()
                .set_fail_allocation_after_for_test(failures)?;
            let result = call_coerce(&runtime, &mut ctx, object.get(), type_name);
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            if result.is_ok() {
                break;
            }
            assert!(
                matches!(result, Err(ObjectError::Storage(_))),
                "{type_name} at {failures}: {result:?}"
            );
            failures += 1;
            assert!(failures < 64, "{type_name} never succeeded");
        }
        assert!(failures > 0, "{type_name} allocated nothing");
    }
    Ok(())
}
