//! `TYPE-OF` in a runtime without CLOS, and when it runs out of storage.

use ncl_object::{
    ArrayElementType, FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext,
    Word, make_bignum_from_i128, make_double, make_specialized_array, make_structure,
};

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_arrays::register_layouts(&runtime)?;
    ncl_types::register(&runtime, &mut ctx)?;
    ncl_types::builtins::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn type_of(runtime: &Runtime, ctx: &mut ThreadContext, object: Word) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", "TYPE-OF")
        .and_then(|word| FunctionObject::try_from(word).ok())
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, function, &[object])
}

fn symbol(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> Result<Word, ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::PackageConflict)?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

#[test]
fn objects_without_a_class_keep_the_name_of_their_kind() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "TYPE-OF")
        .ok_or(ObjectError::UndefinedFunction)?;
    let layout = runtime.register_structure_layout(1)?;
    let structure = make_structure(&mut ctx, &runtime, layout, &[Word::NIL])?;
    let structure = HeapRootedWord::new(&ctx, structure)?;
    let compiled_function = symbol(&runtime, &mut ctx, "COMPILED-FUNCTION")?;
    let structure_object = symbol(&runtime, &mut ctx, "STRUCTURE-OBJECT")?;
    assert_eq!(type_of(&runtime, &mut ctx, function)?, compiled_function);
    assert_eq!(
        type_of(&runtime, &mut ctx, structure.get())?,
        structure_object
    );
    Ok(())
}

#[test]
fn each_failed_allocation_of_a_compound_type_is_reported() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let bignum = make_bignum_from_i128(&mut ctx, &runtime, 1 << 70)?;
    let bignum = HeapRootedWord::new(&ctx, bignum.into())?;
    let float = make_double(&mut ctx, &runtime, 1.5)?;
    let floats = make_specialized_array(
        &mut ctx,
        &runtime,
        ArrayElementType::DoubleFloat,
        &[float.into()],
    )?;
    let floats = HeapRootedWord::new(&ctx, floats)?;
    let five = HeapRootedWord::new(&ctx, Word::fixnum(5))?;
    for (object, conses) in [(&five, 3), (&bignum, 3), (&floats, 4)] {
        // The first call interns the symbols of the answer.
        type_of(&runtime, &mut ctx, object.get())?;
        let mut failures = 0;
        loop {
            ctx.thread_access()
                .set_fail_allocation_after_for_test(failures)?;
            let result = type_of(&runtime, &mut ctx, object.get());
            ctx.thread_access()
                .set_fail_allocation_after_for_test(usize::MAX)?;
            if result.is_ok() {
                break;
            }
            assert!(matches!(result, Err(ObjectError::Storage(_))), "{result:?}");
            failures += 1;
            assert!(failures <= conses, "TYPE-OF allocates {conses} conses");
        }
        assert_eq!(failures, conses);
    }
    Ok(())
}
