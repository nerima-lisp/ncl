//! Tests for nested builtin identity across garbage collection.

use ncl_object::{
    Arity, Builtin, BuiltinArgs, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation,
    BuiltinName, BuiltinPackage, FunctionObject, HeapRootedWord, LambdaList, MultipleValues,
    ObjectError, Runtime, ThreadContext, Word, make_closure, make_code_object, make_simple_fun,
};
use ncl_sys::LowTag;

fn callback(
    _ctx: &mut ThreadContext,
    _runtime: &Runtime,
    args: &BuiltinArgs<'_>,
    _values: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    args.required(0)
}

#[test]
fn nested_lookup_checks_the_registered_identity_after_collection() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    let descriptor = Builtin {
        lambda_list: LambdaList::fixed(&[]),
        convention: BuiltinConvention::Direct(Arity::exact(0)),
    };
    let nested = runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("NESTED-LOOKUP")),
        BuiltinImplementation::direct(descriptor, callback).with_nested_evaluation(),
    )?;
    let nested = HeapRootedWord::new(&ctx, nested.as_word())?;
    let direct = runtime.register_builtin(
        &mut ctx,
        BuiltinIdentifier::new(BuiltinPackage::NclTest, BuiltinName::new("DIRECT-LOOKUP")),
        BuiltinImplementation::direct(descriptor, callback),
    )?;
    let direct = HeapRootedWord::new(&ctx, direct.as_word())?;
    ctx.collect(true)?;
    let nested_function = FunctionObject::try_from(nested.get())?;
    let direct_function = FunctionObject::try_from(direct.get())?;
    assert!(runtime.builtin_allows_nested_evaluation(nested_function));
    assert!(!runtime.builtin_allows_nested_evaluation(direct_function));
    let missing = FunctionObject::try_from(Word::pointer(0x3000, LowTag::OtherPointer))?;
    assert!(!runtime.builtin_allows_nested_evaluation(missing));

    let code = make_code_object(&mut ctx, &runtime, 0, 0, Word::NIL, Word::NIL, Word::NIL)?;
    let impostor = make_simple_fun(&mut ctx, &runtime, 1, Word::NIL, Word::NIL, code)?;
    assert!(
        !runtime.builtin_allows_nested_evaluation(FunctionObject::try_from(impostor.as_word())?)
    );
    let index = ncl_object::get(
        &ctx,
        nested.get(),
        ncl_object::widetag::SIMPLE_FUN,
        ncl_object::function_offset::BUILTIN_INDEX,
    )?;
    ctx.write_object_slot(
        impostor.as_word(),
        ncl_object::function_offset::BUILTIN_INDEX,
        index,
    )?;
    assert!(
        !runtime.builtin_allows_nested_evaluation(FunctionObject::try_from(impostor.as_word())?)
    );
    let code = make_code_object(&mut ctx, &runtime, 0, 0, Word::NIL, Word::NIL, Word::NIL)?;
    let closure = make_closure(&mut ctx, &runtime, 1, Word::NIL, Word::NIL, code, &[index])?;
    assert!(
        !runtime.builtin_allows_nested_evaluation(FunctionObject::try_from(closure.as_word())?)
    );
    direct.release()?;
    nested.release()?;
    Ok(())
}
