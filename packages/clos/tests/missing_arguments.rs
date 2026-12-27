//! Calling a CLOS builtin implementation with too few arguments is refused.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin registration.")]

use ncl_object::{
    ArrayElementType, BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Package, Runtime,
    ThreadContext, Word, make_instance, make_simple_vector, make_specialized_array,
};

#[test]
fn a_missing_required_argument_is_a_type_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();

    for (name, required) in [
        ("%CLOS-DEFINE-CLASS", 3),
        ("CLASS-OF", 1),
        ("SLOT-EXISTS-P", 2),
        ("%CLOS-SET-INITFUNCTION", 1),
        ("%NO-NEXT-METHOD-DEFAULT", 2),
        ("%MAKE-LOAD-FORM-DEFAULT", 1),
        ("%MAKE-LOAD-FORM-CLASS", 1),
        ("%FUNCTION-KEYWORDS-DEFAULT", 1),
    ] {
        let function = ["COMMON-LISP", "NCL-EXT", "NCL-MOP"]
            .iter()
            .find_map(|package| runtime.function(&mut ctx, package, name))
            .unwrap();
        let function = FunctionObject::try_from(function).unwrap();
        let implementation = runtime.builtin_implementation(&ctx, function).unwrap();
        let arguments = [Word::NIL; 3];
        for supplied in 0..required {
            let result = (implementation.function)(
                &mut ctx,
                &runtime,
                &BuiltinArgs::new(arguments.get(..supplied).unwrap()),
                &mut MultipleValues::new(),
            );
            assert!(
                matches!(result, Err(ObjectError::TypeError)),
                "{name} with {supplied} arguments returned {result:?}"
            );
        }
    }
}

#[test]
fn a_specialized_vector_of_another_element_type_is_a_simple_array() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();
    let mut vector =
        make_specialized_array(&mut ctx, &runtime, ArrayElementType::Signed, &[]).unwrap();
    let token = ncl_object::push_root(&mut ctx, &mut vector);
    let class_of = runtime
        .function(&mut ctx, "COMMON-LISP", "CLASS-OF")
        .unwrap();
    let class = runtime
        .call_builtin(
            &mut ctx,
            FunctionObject::try_from(class_of).unwrap(),
            &[vector],
        )
        .unwrap();
    let name = ncl_clos::class_name(&ctx, class).unwrap();
    let text: String = (0..ncl_object::string_length(&ctx, name).unwrap())
        .map(|index| ncl_object::string_ref(&ctx, name, index).unwrap())
        .collect();
    assert_eq!(text, "SIMPLE-ARRAY");
    assert!(ncl_object::pop_root(&mut ctx, token));
}

/// The words of a class descriptor that list its slots and effective slots.
const SLOTS: usize = 2;
const EFFECTIVE_SLOTS: usize = 4;

fn builtin(runtime: &Runtime, ctx: &mut ThreadContext, name: &str) -> FunctionObject {
    let function = runtime.function(ctx, "COMMON-LISP", name).unwrap();
    FunctionObject::try_from(function).unwrap()
}

#[test]
fn slot_access_through_a_malformed_class_is_an_error() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();

    for words in [0, EFFECTIVE_SLOTS + 2] {
        let filler = vec![Word::fixnum(1); words];
        let mut class = make_simple_vector(&mut ctx, &runtime, &filler).unwrap();
        let class_token = ncl_object::push_root(&mut ctx, &mut class);
        let mut instance: Word = make_instance(&mut ctx, &runtime, class, &[])
            .unwrap()
            .into();
        let instance_token = ncl_object::push_root(&mut ctx, &mut instance);
        // A slot position skips the lookup by name, so the failure comes from
        // reading or writing the slot itself.
        for slot in [Word::NIL, Word::fixnum(0)] {
            for name in ["SLOT-VALUE", "SLOT-BOUNDP", "SLOT-MAKUNBOUND"] {
                let function = builtin(&runtime, &mut ctx, name);
                let result = runtime.call_builtin(&mut ctx, function, &[instance, slot]);
                assert!(result.is_err(), "{name} with {words} words: {result:?}");
            }
            let function = builtin(&runtime, &mut ctx, "SLOT-VALUE-SET");
            let result = runtime.call_builtin(&mut ctx, function, &[instance, slot, Word::NIL]);
            assert!(result.is_err(), "writing with {words} words: {result:?}");
        }
        assert!(ncl_object::pop_root(&mut ctx, instance_token));
        assert!(ncl_object::pop_root(&mut ctx, class_token));
    }
}

#[test]
fn an_initfunction_needs_a_well_formed_slot_list() {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();
    let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let package = Package::from_word(package);
    let mut name = package
        .intern(&mut ctx, &runtime, "NCL-BROKEN-CLASS")
        .unwrap()
        .0;
    let name_token = ncl_object::push_root(&mut ctx, &mut name);
    let define = builtin(&runtime, &mut ctx, "%CLOS-DEFINE-CLASS");
    runtime
        .call_builtin(&mut ctx, define, &[name, Word::NIL, Word::NIL])
        .unwrap();
    let set = builtin(&runtime, &mut ctx, "%CLOS-SET-INITFUNCTION");
    let undefined = package
        .intern(&mut ctx, &runtime, "NCL-UNDEFINED-CLASS")
        .unwrap()
        .0;
    let missing = runtime.call_builtin(&mut ctx, set, &[undefined, name, Word::NIL]);
    assert!(missing.is_err(), "{missing:?}");

    // A slot descriptor too short to hold an initfunction.
    let mut descriptor = make_simple_vector(&mut ctx, &runtime, &[name]).unwrap();
    let descriptor_token = ncl_object::push_root(&mut ctx, &mut descriptor);
    let mut slots = make_simple_vector(&mut ctx, &runtime, &[descriptor]).unwrap();
    let slots_token = ncl_object::push_root(&mut ctx, &mut slots);
    for list in [slots, Word::fixnum(1)] {
        let class = runtime.class(&mut ctx, "COMMON-LISP::NCL-BROKEN-CLASS");
        let class = class
            .or_else(|| runtime.class(&mut ctx, "NCL-BROKEN-CLASS"))
            .unwrap();
        ncl_object::simple_vector_set(&mut ctx, class, SLOTS, list).unwrap();
        let set = builtin(&runtime, &mut ctx, "%CLOS-SET-INITFUNCTION");
        let result = runtime.call_builtin(&mut ctx, set, &[name, name, Word::NIL]);
        assert!(result.is_err(), "{result:?}");
    }
    assert!(ncl_object::pop_root(&mut ctx, slots_token));
    assert!(ncl_object::pop_root(&mut ctx, descriptor_token));
    assert!(ncl_object::pop_root(&mut ctx, name_token));
}
