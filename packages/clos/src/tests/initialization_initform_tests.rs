//! CLHS 7.1 and 7.3: which slots an `:INITFORM` fills, and that a malformed
//! class or slot descriptor is an error.

use super::*;
use ncl_object::{
    Arity, Builtin, BuiltinConvention, BuiltinIdentifier, BuiltinImplementation, LambdaList,
    RustBuiltin,
};

const VALUE: Word = Word::fixnum(7);
const STRUCTURE: Word = Word::fixnum(0);
const SHRINKING: &str = "SHRINKING";
const DAMAGED: &str = "DAMAGED";

/// An initfunction that returns `VALUE`.
const ANSWER: RustBuiltin = |_, _, _, _| Ok(VALUE);

fn fail(
    _: &mut ThreadContext,
    _: &Runtime,
    _: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    Err(ObjectError::UndefinedFunction)
}

/// Replace the slots of the class `name` while an instance is initialized.
fn replace_slots(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    slots: Word,
) -> Result<Word, ObjectError> {
    let class = runtime.class(ctx, name).ok_or(ObjectError::TypeError)?;
    ncl_object::simple_vector_set(ctx, class, CLASS_EFFECTIVE_SLOTS, slots)?;
    Ok(VALUE)
}

fn shrink(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    replace_slots(ctx, runtime, SHRINKING, Word::NIL)
}

fn damage(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    _: &BuiltinArgs<'_>,
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    replace_slots(ctx, runtime, DAMAGED, Word::fixnum(1))
}

/// A function of no arguments that runs `callback`.
fn initfunction(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &'static str,
    callback: RustBuiltin,
) -> Result<Word, ObjectError> {
    let implementation = BuiltinImplementation::direct(
        Builtin {
            lambda_list: LambdaList::fixed(&[]),
            convention: BuiltinConvention::Direct(Arity::exact(0)),
        },
        callback,
    );
    let identifier = BuiltinIdentifier::new(BuiltinPackage::CommonLisp, BuiltinName::new(name));
    runtime.register_builtin(ctx, identifier, implementation)?;
    runtime
        .function(ctx, COMMON_LISP, name)
        .ok_or(ObjectError::UndefinedFunction)
}

fn class_with_slots(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    slots: &[Word],
    kind: Word,
) -> Result<Word, ObjectError> {
    let slots = ncl_object::make_simple_vector(ctx, runtime, slots)?;
    make_class(ctx, runtime, Word::NIL, Word::NIL, slots, kind)
}

fn shared_initialize(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    instance: Word,
    names: Word,
) -> Result<Word, ObjectError> {
    call(ctx, runtime, "SHARED-INITIALIZE", &[instance, names])
}

#[test]
fn an_initform_fills_the_slots_that_are_asked_for() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let function = initfunction(&mut ctx, &runtime, "%TEST-ANSWER", ANSWER)?;
    let name = Word::fixnum(411);
    let other = ncl_object::make_cons(&mut ctx, &runtime, Word::fixnum(412), Word::NIL)?;
    let asked = ncl_object::make_cons(&mut ctx, &runtime, name, Word::NIL)?;
    let descriptor = [name, name, function];
    for kind in [Word::NIL, STRUCTURE] {
        let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &descriptor, kind)?;
        let made = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class])?;
        assert_eq!(first_slot(&ctx, made)?, VALUE);

        // check-added-lines: allow(unbound) an instance before its initialization
        let instance = allocate_instance(&mut ctx, &runtime, class, &[Word::UNBOUND])?.as_word();
        for names in [Word::NIL, other] {
            shared_initialize(&mut ctx, &runtime, instance, names)?;
            assert!(first_slot(&ctx, instance)?.is_unbound());
        }
        shared_initialize(&mut ctx, &runtime, instance, asked)?;
        assert_eq!(first_slot(&ctx, instance)?, VALUE);
    }
    Ok(())
}

#[test]
fn a_subclass_inherits_the_initform_of_a_slot() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let function = initfunction(&mut ctx, &runtime, "%TEST-ANSWER", ANSWER)?;
    let descriptor = [Word::fixnum(413), Word::NIL, function];
    let parent = class_with_slot(&mut ctx, &runtime, Word::NIL, &descriptor, Word::NIL)?;
    let other = [Word::fixnum(414)];
    let child = class_with_slot(&mut ctx, &runtime, parent, &other, Word::NIL)?;
    let instance = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[child])?;
    assert_eq!(first_slot(&ctx, instance)?, VALUE);
    Ok(())
}

#[test]
fn an_error_in_an_initform_leaves_the_slot_unbound() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let function = initfunction(&mut ctx, &runtime, "%TEST-FAIL", fail)?;
    let descriptor = [Word::fixnum(415), Word::NIL, function];
    let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &descriptor, Word::NIL)?;
    // check-added-lines: allow(unbound) an instance before its initialization
    let instance = allocate_instance(&mut ctx, &runtime, class, &[Word::UNBOUND])?.as_word();
    assert_eq!(
        shared_initialize(&mut ctx, &runtime, instance, Word::TRUE),
        Err(ObjectError::UndefinedFunction)
    );
    assert!(first_slot(&ctx, instance)?.is_unbound());
    Ok(())
}

#[test]
fn an_initform_that_removes_the_slots_of_the_class_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let callbacks: [(&str, &'static str, RustBuiltin, ObjectError); 2] = [
        (SHRINKING, "%TEST-SHRINK", shrink, ObjectError::Layout),
        (DAMAGED, "%TEST-DAMAGE", damage, ObjectError::TypeError),
    ];
    for (class_name, function_name, callback, expected) in callbacks {
        let function = initfunction(&mut ctx, &runtime, function_name, callback)?;
        let first = [Word::fixnum(416), Word::NIL, function];
        let first = ncl_object::make_simple_vector(&mut ctx, &runtime, &first)?;
        let second = [Word::fixnum(417), Word::NIL, function];
        let second = ncl_object::make_simple_vector(&mut ctx, &runtime, &second)?;
        let class = class_with_slots(&mut ctx, &runtime, &[first, second], Word::NIL)?;
        runtime.define_class(&mut ctx, class_name.to_owned(), class)?;
        // check-added-lines: allow(unbound) an instance before its initialization
        let empty = [Word::UNBOUND; 2];
        let instance = allocate_instance(&mut ctx, &runtime, class, &empty)?.as_word();
        let result = shared_initialize(&mut ctx, &runtime, instance, Word::TRUE);
        assert_eq!(result, Err(expected), "{class_name}");
    }
    Ok(())
}

#[test]
fn a_bare_slot_name_is_its_own_initarg() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(418);
    let class = class_with_slots(&mut ctx, &runtime, &[name], STRUCTURE)?;
    let given = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class, name, VALUE])?;
    assert_eq!(first_slot(&ctx, given)?, VALUE);
    let empty = call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class])?;
    assert!(first_slot(&ctx, empty)?.is_unbound());
    Ok(())
}

#[test]
fn a_slot_descriptor_with_a_wrong_length_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(419);
    // A length word that is not a number, and one past the last element.
    // REINITIALIZE-INSTANCE reads the name and the initargs, not the initform.
    let descriptors: [(&[Word], Word, bool); 4] = [
        (&[name, Word::NIL], Word::NIL, true),
        (&[], Word::fixnum(1), true),
        (&[name], Word::fixnum(2), true),
        (&[name, Word::NIL], Word::fixnum(3), false),
    ];
    for (fields, length, read_by_reinitialize) in descriptors {
        for kind in [Word::NIL, STRUCTURE] {
            let descriptor = ncl_object::make_simple_vector(&mut ctx, &runtime, fields)?;
            let class = class_with_slots(&mut ctx, &runtime, &[name], kind)?;
            let slots = ncl_object::make_simple_vector(&mut ctx, &runtime, &[descriptor])?;
            for field in [CLASS_SLOTS, CLASS_EFFECTIVE_SLOTS] {
                ncl_object::simple_vector_set(&mut ctx, class, field, slots)?;
            }
            // check-added-lines: allow(unbound) an instance before its initialization
            let empty = [Word::UNBOUND];
            let instance = allocate_instance(&mut ctx, &runtime, class, &empty)?.as_word();
            ctx.write_object_slot(descriptor, 0, length)?;
            assert!(shared_initialize(&mut ctx, &runtime, instance, Word::TRUE).is_err());
            let result = call(&mut ctx, &runtime, "REINITIALIZE-INSTANCE", &[instance]);
            assert_eq!(result.is_err(), read_by_reinitialize);
        }
    }
    Ok(())
}

#[test]
fn reinitialization_reads_slot_metadata_after_an_earlier_call() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(419);
    let class = class_with_slots(&mut ctx, &runtime, &[name], Word::NIL)?;
    let instance = allocate_instance(&mut ctx, &runtime, class, &[Word::UNBOUND])?.as_word();
    call(&mut ctx, &runtime, "REINITIALIZE-INSTANCE", &[instance])?;
    ncl_object::simple_vector_set(&mut ctx, class, CLASS_EFFECTIVE_SLOTS, Word::fixnum(5))?;
    assert!(call(&mut ctx, &runtime, "REINITIALIZE-INSTANCE", &[instance]).is_err());
    Ok(())
}

#[test]
fn malformed_direct_slots_are_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(422);
    let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &[name], Word::NIL)?;
    let arguments = [class, name, VALUE];

    // A bare name in the class, and a superclass too short to have slots.
    let slots = ncl_object::make_simple_vector(&mut ctx, &runtime, &[name])?;
    ncl_object::simple_vector_set(&mut ctx, class, CLASS_SLOTS, slots)?;
    let short = ncl_object::make_simple_vector(&mut ctx, &runtime, &[Word::NIL, Word::NIL])?;
    ncl_object::simple_vector_set(&mut ctx, class, CLASS_DIRECT_SUPERCLASS, short)?;
    let instance = call(&mut ctx, &runtime, "MAKE-INSTANCE", &arguments)?;
    assert_eq!(first_slot(&ctx, instance)?, VALUE);

    // A length word past the last slot, and a descriptor without a length.
    ctx.write_object_slot(slots, 0, Word::fixnum(4))?;
    assert!(shared_initialize(&mut ctx, &runtime, instance, Word::TRUE).is_err());
    ctx.write_object_slot(slots, 0, Word::fixnum(1))?;
    shared_initialize(&mut ctx, &runtime, instance, Word::TRUE)?;
    let descriptor = ncl_object::make_simple_vector(&mut ctx, &runtime, &[name])?;
    ncl_object::simple_vector_set(&mut ctx, slots, 0, descriptor)?;
    ctx.write_object_slot(descriptor, 0, Word::NIL)?;
    assert!(shared_initialize(&mut ctx, &runtime, instance, Word::TRUE).is_err());
    let empty = ncl_object::make_simple_vector(&mut ctx, &runtime, &[])?;
    ncl_object::simple_vector_set(&mut ctx, slots, 0, empty)?;
    ctx.write_object_slot(empty, 0, Word::fixnum(1))?;
    assert!(shared_initialize(&mut ctx, &runtime, instance, Word::TRUE).is_err());
    Ok(())
}

#[test]
fn a_malformed_class_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(420);
    let improper = ncl_object::make_cons(&mut ctx, &runtime, name, Word::fixnum(1))?;
    let bad_initargs = [name, improper];
    let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &bad_initargs, STRUCTURE)?;
    assert!(call(&mut ctx, &runtime, "MAKE-INSTANCE", &[class]).is_err());

    let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &[name], Word::NIL)?;
    // check-added-lines: allow(unbound) an instance before its initialization
    let instance = allocate_instance(&mut ctx, &runtime, class, &[Word::UNBOUND])?.as_word();
    for (field, malformed) in [
        (CLASS_DIRECT_SUPERCLASS, improper),
        (CLASS_EFFECTIVE_SLOTS, Word::fixnum(1)),
    ] {
        let previous = simple_vector_ref(&ctx, class, field)?;
        ncl_object::simple_vector_set(&mut ctx, class, field, malformed)?;
        assert!(shared_initialize(&mut ctx, &runtime, instance, Word::TRUE).is_err());
        ncl_object::simple_vector_set(&mut ctx, class, field, previous)?;
    }
    shared_initialize(&mut ctx, &runtime, instance, Word::TRUE).map(|_| ())
}

#[test]
fn an_instance_with_too_few_slots_is_an_error() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = setup()?;
    let name = Word::fixnum(421);
    let descriptor = [name, Word::NIL, VALUE];
    let class = class_with_slot(&mut ctx, &runtime, Word::NIL, &descriptor, Word::NIL)?;
    let instance = allocate_instance(&mut ctx, &runtime, class, &[])?.as_word();
    for initargs in [&[] as &[Word], &[name, VALUE]] {
        let mut arguments = vec![instance, Word::TRUE];
        arguments.extend_from_slice(initargs);
        let result = call(&mut ctx, &runtime, "SHARED-INITIALIZE", &arguments);
        assert_eq!(result, Err(ObjectError::TypeError));
    }
    Ok(())
}
