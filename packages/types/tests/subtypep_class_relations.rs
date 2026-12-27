//! How certain `SUBTYPEP` is about names that reach the class graph.

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Package, Runtime, ThreadContext,
    Word, make_simple_vector, pop_root, push_root,
};

fn symbol(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

/// Registers a class under `name` whose direct superclass field is `superclass`.
fn class(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    superclass: Word,
) -> Result<(), ObjectError> {
    let symbol = symbol(ctx, runtime, name)?;
    let class = make_simple_vector(ctx, runtime, &[symbol, superclass, Word::NIL])?;
    runtime.define_class(ctx, name, class)
}

fn runtime_with_subtypep() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_types::register(&runtime, &mut ctx)?;
    ncl_types::builtins::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

/// Both values of `(SUBTYPEP 'sub 'sup)`.
fn subtypep(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    sub: &str,
    sup: &str,
) -> Result<Vec<Word>, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", "SUBTYPEP")
        .ok_or(ObjectError::UndefinedFunction)?;
    let implementation = runtime
        .builtin_implementation(ctx, FunctionObject::try_from(function)?)
        .ok_or(ObjectError::UndefinedFunction)?;
    let mut sub = symbol(ctx, runtime, sub)?;
    let sub_root = push_root(ctx, &mut sub);
    let mut sup = symbol(ctx, runtime, sup)?;
    let sup_root = push_root(ctx, &mut sup);
    let mut values = MultipleValues::new();
    let result =
        (implementation.function)(ctx, runtime, &BuiltinArgs::new(&[sub, sup]), &mut values);
    assert!(pop_root(ctx, sup_root));
    assert!(pop_root(ctx, sub_root));
    result?;
    Ok(values.as_slice().to_vec())
}

#[test]
fn a_named_type_is_surely_outside_a_structure_class_only() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_subtypep()?;
    class(&mut ctx, &runtime, "SYMBOL", Word::NIL)?;
    class(&mut ctx, &runtime, "NCL-PLAIN-CLASS", Word::NIL)?;
    assert_eq!(
        subtypep(&mut ctx, &runtime, "SYMBOL", "NCL-PLAIN-CLASS")?,
        [Word::NIL, Word::NIL]
    );

    class(&mut ctx, &runtime, "STRUCTURE-OBJECT", Word::NIL)?;
    let structure_object = runtime
        .class(&mut ctx, "STRUCTURE-OBJECT")
        .ok_or(ObjectError::TypeError)?;
    class(&mut ctx, &runtime, "NCL-POINT", structure_object)?;
    assert_eq!(
        subtypep(&mut ctx, &runtime, "SYMBOL", "NCL-POINT")?,
        [Word::NIL, Word::TRUE]
    );
    Ok(())
}

#[test]
fn a_broken_cons_class_leaves_atom_uncertain() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = runtime_with_subtypep()?;
    class(&mut ctx, &runtime, "NCL-PLAIN-CLASS", Word::NIL)?;
    class(&mut ctx, &runtime, "CONS", Word::NIL)?;
    assert_eq!(
        subtypep(&mut ctx, &runtime, "NCL-PLAIN-CLASS", "ATOM")?,
        [Word::TRUE, Word::TRUE]
    );

    class(&mut ctx, &runtime, "CONS", Word::fixnum(1))?;
    assert_eq!(
        subtypep(&mut ctx, &runtime, "NCL-PLAIN-CLASS", "ATOM")?,
        [Word::NIL, Word::NIL]
    );
    Ok(())
}
