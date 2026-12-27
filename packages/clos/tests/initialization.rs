//! Integration tests for CLOS instance initialization and slot setup.

#![expect(
    clippy::unwrap_used,
    reason = "tests assert on initialization protocol"
)]

use ncl_object::{
    FunctionObject, Instance, Package, Runtime, ThreadContext, Word, make_simple_vector, pop_root,
    push_root, slot_ref, slot_set,
};

#[expect(
    dead_code,
    reason = "Library package registration consumes aliases, but this path-included test compiles the module separately."
)]
#[path = "../src/initialization.rs"]
mod initialization;

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();
    initialization::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn function(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    package: &str,
    name: &str,
) -> FunctionObject {
    FunctionObject::try_from(runtime.function(ctx, package, name).unwrap()).unwrap()
}

fn class_with_slots(ctx: &mut ThreadContext, runtime: &Runtime, keys: &[Word]) -> Word {
    let slots = make_simple_vector(ctx, runtime, keys).unwrap();
    ncl_clos::make_class(ctx, runtime, Word::NIL, Word::NIL, slots, Word::fixnum(0)).unwrap()
}

#[test]
fn make_instance_applies_initargs_and_initialize_instance_returns_instance() {
    let (runtime, mut ctx) = setup();
    let key = Word::fixnum(17);
    let class = class_with_slots(&mut ctx, &runtime, &[key]);
    let make = function(&runtime, &mut ctx, "COMMON-LISP", "MAKE-INSTANCE");
    let instance = runtime
        .call_builtin(&mut ctx, make, &[class, key, Word::TRUE])
        .unwrap();
    let slot_value = function(&runtime, &mut ctx, "COMMON-LISP", "SLOT-VALUE");
    assert_eq!(
        runtime
            .call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(0)])
            .unwrap(),
        Word::TRUE
    );

    let initialize = function(&runtime, &mut ctx, "COMMON-LISP", "INITIALIZE-INSTANCE");
    let result = runtime
        .call_builtin(&mut ctx, initialize, &[instance, key, Word::NIL])
        .unwrap();
    assert_eq!(result, instance);
    assert_eq!(
        runtime
            .call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(0)])
            .unwrap(),
        Word::NIL
    );
}

#[test]
fn initialization_paths_survive_gc_stress_and_strict_forwarding() {
    let (runtime, mut ctx) = setup();
    let key = Word::fixnum(71);
    let mut class = class_with_slots(&mut ctx, &runtime, &[key]);
    let class_token = push_root(&mut ctx, &mut class);
    let make = function(&runtime, &mut ctx, "COMMON-LISP", "MAKE-INSTANCE");
    let mut make_word = make.as_word();
    let make_token = push_root(&mut ctx, &mut make_word);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);

    let instance = runtime
        .call_builtin(
            &mut ctx,
            FunctionObject::try_from(make_word).unwrap(),
            &[class, key, Word::TRUE],
        )
        .unwrap();
    let mut instance = instance;
    let instance_token = push_root(&mut ctx, &mut instance);
    assert_eq!(
        slot_ref(&ctx, Instance::from_word(instance), 0),
        Ok(Word::TRUE)
    );
    slot_set(&mut ctx, Instance::from_word(instance), 0, Word::NIL).unwrap();
    assert_eq!(
        slot_ref(&ctx, Instance::from_word(instance), 0),
        Ok(Word::NIL)
    );
    assert!(pop_root(&mut ctx, instance_token));
    assert!(pop_root(&mut ctx, make_token));
    assert!(pop_root(&mut ctx, class_token));
}

#[test]
fn make_instance_symbol_initarg_survives_gc_stress_and_strict_forwarding() {
    let (runtime, mut ctx) = setup();
    let package = runtime.find_package(&ctx, "KEYWORD").unwrap();
    let (mut key, _) = Package::from_word(package)
        .intern(&mut ctx, &runtime, "N26-SYMBOL-INITARG")
        .unwrap();
    let key_token = push_root(&mut ctx, &mut key);
    let mut class = class_with_slots(&mut ctx, &runtime, &[key]);
    let class_token = push_root(&mut ctx, &mut class);
    let make = function(&runtime, &mut ctx, "COMMON-LISP", "MAKE-INSTANCE");
    let mut make_word = make.as_word();
    let make_token = push_root(&mut ctx, &mut make_word);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);

    let mut instance = runtime
        .call_builtin(
            &mut ctx,
            FunctionObject::try_from(make_word).unwrap(),
            &[class, key, Word::TRUE],
        )
        .unwrap();
    let instance_token = push_root(&mut ctx, &mut instance);
    assert_eq!(
        slot_ref(&ctx, Instance::from_word(instance), 0),
        Ok(Word::TRUE)
    );

    assert!(pop_root(&mut ctx, instance_token));
    assert!(pop_root(&mut ctx, make_token));
    assert!(pop_root(&mut ctx, class_token));
    assert!(pop_root(&mut ctx, key_token));
}

#[test]
fn shared_initialize_survives_gc_stress_and_strict_forwarding() {
    let (runtime, mut ctx) = setup();
    let key = Word::fixnum(72);
    let class = class_with_slots(&mut ctx, &runtime, &[key]);
    let instance = ncl_clos::make_instance(&mut ctx, &runtime, class, &[Word::UNBOUND]).unwrap();
    let shared = function(&runtime, &mut ctx, "COMMON-LISP", "SHARED-INITIALIZE");
    let mut instance_word = instance;
    let instance_token = push_root(&mut ctx, &mut instance_word);
    let mut shared_word = shared.as_word();
    let shared_token = push_root(&mut ctx, &mut shared_word);
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    assert_eq!(
        runtime
            .call_builtin(
                &mut ctx,
                FunctionObject::try_from(shared_word).unwrap(),
                &[instance_word, Word::TRUE, key, Word::TRUE],
            )
            .unwrap(),
        instance_word
    );
    assert_eq!(
        slot_ref(&ctx, Instance::from_word(instance_word), 0),
        Ok(Word::TRUE)
    );
    assert!(pop_root(&mut ctx, shared_token));
    assert!(pop_root(&mut ctx, instance_token));
}

#[test]
fn class_definition_survives_gc_stress_and_strict_forwarding() {
    let (runtime, mut ctx) = setup();
    ctx.set_gc_stress(true);
    ctx.set_strict_forwarding(true);
    let class = class_with_slots(&mut ctx, &runtime, &[Word::fixnum(73)]);
    let mut class_word = class;
    let class_token = push_root(&mut ctx, &mut class_word);
    let instance =
        ncl_clos::make_instance(&mut ctx, &runtime, class_word, &[Word::UNBOUND]).unwrap();
    assert_eq!(
        slot_ref(&ctx, Instance::from_word(instance), 0),
        Ok(Word::UNBOUND)
    );
    assert!(pop_root(&mut ctx, class_token));
}

#[test]
fn shared_initialize_rejects_odd_initargs_and_non_instance() {
    let (runtime, mut ctx) = setup();
    let shared = function(&runtime, &mut ctx, "COMMON-LISP", "SHARED-INITIALIZE");
    assert_eq!(
        runtime.call_builtin(&mut ctx, shared, &[Word::NIL, Word::TRUE, Word::fixnum(1)],),
        Err(ncl_object::ObjectError::TypeError)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, shared, &[Word::NIL, Word::TRUE]),
        Err(ncl_object::ObjectError::TypeError)
    );
}

#[test]
fn make_instance_initializes_slots_inherited_through_three_generations() {
    let (runtime, mut ctx) = setup();
    let root_slot = Word::fixnum(101);
    let middle_slot = Word::fixnum(102);
    let leaf_slot = Word::fixnum(103);
    let root = class_with_slots(&mut ctx, &runtime, &[root_slot]);
    let middle_slots = make_simple_vector(&mut ctx, &runtime, &[middle_slot]).unwrap();
    let middle = ncl_clos::make_class(
        &mut ctx,
        &runtime,
        Word::fixnum(201),
        root,
        middle_slots,
        Word::fixnum(0),
    )
    .unwrap();
    let leaf_slots = make_simple_vector(&mut ctx, &runtime, &[leaf_slot]).unwrap();
    let leaf = ncl_clos::make_class(
        &mut ctx,
        &runtime,
        Word::fixnum(202),
        middle,
        leaf_slots,
        Word::fixnum(0),
    )
    .unwrap();
    let make = function(&runtime, &mut ctx, "COMMON-LISP", "MAKE-INSTANCE");
    let instance = runtime
        .call_builtin(
            &mut ctx,
            make,
            &[
                leaf,
                root_slot,
                Word::fixnum(11),
                middle_slot,
                Word::fixnum(22),
                leaf_slot,
                Word::fixnum(33),
            ],
        )
        .unwrap();
    let slot_value = function(&runtime, &mut ctx, "COMMON-LISP", "SLOT-VALUE");
    assert_eq!(
        runtime
            .call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(0)])
            .unwrap(),
        Word::fixnum(11)
    );
    assert_eq!(
        runtime
            .call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(1)])
            .unwrap(),
        Word::fixnum(22)
    );
    assert_eq!(
        runtime
            .call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(2)])
            .unwrap(),
        Word::fixnum(33)
    );
}

#[test]
fn reinitialize_and_update_instance_only_apply_supplied_initargs() {
    let (runtime, mut ctx) = setup();
    let first_key = Word::fixnum(301);
    let second_key = Word::fixnum(302);
    let class = class_with_slots(&mut ctx, &runtime, &[first_key, second_key]);
    let make = function(&runtime, &mut ctx, "COMMON-LISP", "MAKE-INSTANCE");
    let instance = runtime
        .call_builtin(
            &mut ctx,
            make,
            &[
                class,
                first_key,
                Word::fixnum(11),
                second_key,
                Word::fixnum(22),
            ],
        )
        .unwrap();
    let slot_value = function(&runtime, &mut ctx, "COMMON-LISP", "SLOT-VALUE");
    let reinitialize = function(&runtime, &mut ctx, "COMMON-LISP", "REINITIALIZE-INSTANCE");
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            reinitialize,
            &[instance, first_key, Word::fixnum(33)]
        ),
        Ok(instance)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(0)]),
        Ok(Word::fixnum(33))
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(1)]),
        Ok(Word::fixnum(22))
    );

    let update = function(&runtime, &mut ctx, "COMMON-LISP", "UPDATE-INSTANCE");
    assert_eq!(
        runtime.call_builtin(&mut ctx, update, &[instance, second_key, Word::fixnum(44)]),
        Ok(instance)
    );
    assert_eq!(
        runtime.call_builtin(&mut ctx, slot_value, &[instance, Word::fixnum(1)]),
        Ok(Word::fixnum(44))
    );
}
