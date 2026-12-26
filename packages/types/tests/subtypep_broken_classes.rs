//! `SUBTYPEP` is uncertain about a class whose superclass field is broken.

use ncl_object::{
    FunctionObject, MultipleValues, ObjectError, Package, Runtime, ThreadContext, Word,
    make_simple_vector, pop_root, push_root,
};

/// Registers a class under `name` whose direct superclass field is `superclass`,
/// and returns its name symbol.
fn class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    superclass: Word,
) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP").expect("line 16");
    let symbol = Package::from_word(package)
        .intern(ctx, runtime, name)
        .expect("line 17")
        .0;
    let class =
        make_simple_vector(ctx, runtime, &[symbol, superclass, Word::NIL]).expect("line 18");
    runtime.define_class(ctx, name, class).expect("line 19");
    Ok(symbol)
}

/// Whether the structure classes have their common superclass registered.
fn answers(structures: bool) -> Result<(), ObjectError> {
    let runtime = Runtime::new().expect("line 25");
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).expect("line 27");
    ncl_types::register(&runtime).expect("line 28");
    if structures {
        class(&mut ctx, &runtime, "STRUCTURE-OBJECT", Word::NIL).expect("line 30");
    }
    let mut sub = class(&mut ctx, &runtime, "NCL-SOUND-CLASS", Word::NIL).expect("line 32");
    let sub_root = push_root(&mut ctx, &mut sub);
    let mut sup = class(&mut ctx, &runtime, "NCL-BROKEN-CLASS", Word::fixnum(1)).expect("line 34");
    let sup_root = push_root(&mut ctx, &mut sup);
    let subtypep = runtime
        .function(&mut ctx, "COMMON-LISP", "SUBTYPEP")
        .ok_or(ObjectError::UndefinedFunction)
        .expect("line 38");
    let subtypep = FunctionObject::try_from(subtypep).expect("line 39");
    let implementation = runtime
        .builtin_implementation(&ctx, subtypep)
        .ok_or(ObjectError::UndefinedFunction)
        .expect("line 42");
    let mut values = MultipleValues::new();

    let result = (implementation.function)(
        &mut ctx,
        &runtime,
        &ncl_object::BuiltinArgs::new(&[sub, sup]),
        &mut values,
    );

    assert_eq!(result, Ok(Word::NIL), "structures: {structures}");
    assert!(pop_root(&mut ctx, sup_root));
    assert!(pop_root(&mut ctx, sub_root));
    Ok(())
}

#[test]
fn a_broken_superclass_field_leaves_the_answer_negative() -> Result<(), ObjectError> {
    answers(false)?;
    answers(true)
}
