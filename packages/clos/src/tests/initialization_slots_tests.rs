use super::*;

#[path = "initialization_initform_tests.rs"]
mod initialization_initform_tests;

fn setup() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, COMMON_LISP, name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = ncl_object::FunctionObject::try_from(function)?;
    runtime.call_builtin(ctx, function, arguments)
}

/// A class with one direct slot, described by `descriptor`.
fn class_with_slot(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    superclass: Word,
    descriptor: &[Word],
    kind: Word,
) -> Result<Word, ObjectError> {
    let descriptor = ncl_object::make_simple_vector(ctx, runtime, descriptor)?;
    let slots = ncl_object::make_simple_vector(ctx, runtime, &[descriptor])?;
    make_class(ctx, runtime, Word::NIL, superclass, slots, kind)
}

fn first_slot(ctx: &ThreadContext, instance: Word) -> Result<Word, ObjectError> {
    ncl_object::slot_ref(ctx, ncl_object::Instance::from_word(instance), 0)
}

#[test]
fn a_slot_without_an_initarg_is_keyed_by_its_name() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(401);
    let value = Word::fixnum(11);
    let structure = Word::fixnum(0);
    let definitions: [(&[Word], Word); 4] = [
        (&[name], Word::NIL),
        (&[name, Word::NIL], Word::NIL),
        (&[name], structure),
        (&[name, Word::NIL], structure),
    ];
    for (descriptor, kind) in definitions {
        let class = class_with_slot(&mut ctx, &runtime, Word::NIL, descriptor, kind)?;
        let given = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class, name, value])?;
        assert_eq!(first_slot(&ctx, given)?, value);
        let empty = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class])?;
        assert!(first_slot(&ctx, empty)?.is_unbound());
    }
    Ok(())
}

#[test]
fn a_superclass_slot_without_an_initform_leaves_the_slot_unbound() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(402);
    let parent = class_with_slot(&mut ctx, &runtime, Word::NIL, &[name], Word::NIL)?;
    // check-added-lines: allow(unbound) a slot descriptor without :INITFORM
    let descriptor = [name, Word::NIL, Word::UNBOUND];
    let child = class_with_slot(&mut ctx, &runtime, parent, &descriptor, Word::NIL)?;
    let instance = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[child])?;
    assert!(first_slot(&ctx, instance)?.is_unbound());
    Ok(())
}

#[test]
fn initialization_rejects_a_superclass_with_malformed_slots() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(403);
    // check-added-lines: allow(unbound) a slot descriptor without :INITFORM
    let descriptor = [name, name, Word::UNBOUND];
    let parent = class_with_slot(&mut ctx, &runtime, Word::NIL, &descriptor, Word::NIL)?;
    let child = make_class(&mut ctx, &runtime, Word::NIL, parent, Word::NIL, Word::NIL)?;
    let arguments = [child, name, Word::fixnum(1)];
    let instance = call(&mut ctx, &runtime, "MAKE-INSTANCE", &arguments)?;

    let improper = ncl_object::make_cons(&mut ctx, &runtime, name, Word::fixnum(1))?;
    let bad_descriptor = ncl_object::make_simple_vector(&mut ctx, &runtime, &[name, improper])?;
    let bad_initargs = ncl_object::make_simple_vector(&mut ctx, &runtime, &[bad_descriptor])?;
    for malformed in [Word::fixnum(1), bad_initargs] {
        ncl_object::simple_vector_set(&mut ctx, parent, CLASS_SLOTS, malformed)?;
        assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &arguments).is_err());
        let reset = [instance, Word::TRUE];
        assert!(call(&mut ctx, &runtime, "SHARED-INITIALIZE", &reset).is_err());
    }
    Ok(())
}

#[test]
fn shared_initialize_rejects_an_improper_list_of_slot_names() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(404);
    let descriptor = [name, name, Word::fixnum(7)];
    let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &descriptor, Word::NIL)?;
    let instance = call(&mut ctx, &runtime, "ALLOCATE-INSTANCE", &[class])?;
    let improper = ncl_object::make_cons(&mut ctx, &runtime, Word::TRUE, Word::fixnum(1))?;
    let result = call(
        &mut ctx,
        &runtime,
        "SHARED-INITIALIZE",
        &[instance, improper],
    );
    assert_eq!(result, Err(ObjectError::TypeError));
    assert!(first_slot(&ctx, instance)?.is_unbound());
    Ok(())
}
