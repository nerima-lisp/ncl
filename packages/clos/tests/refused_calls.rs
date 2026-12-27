//! The object protocol, CALL-NEXT-METHOD and the class functions refuse malformed
//! words and report a failed allocation.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin registration.")]

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Runtime, StorageCondition,
    ThreadContext, Word, make_simple_vector,
};

/// Neither a list nor a vector.
const NUMBER: Word = Word::fixnum(5);
/// The field of a class with the vector of its effective slots.
const EFFECTIVE_SLOTS: usize = 4;
/// The field of a class with the marker of its kind.
const KIND: usize = 3;
const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds a sweep, far above the allocations of one call.
const ALLOCATION_LIMIT: usize = 1024;

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    call_failing_after(runtime, ctx, name, arguments, usize::MAX)
}

/// Calls the builtin `name`, whose allocation number `count` fails.
fn call_failing_after(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[Word],
    count: usize,
) -> Result<Word, ObjectError> {
    let function = ["COMMON-LISP", "NCL-EXT"]
        .iter()
        .find_map(|package| runtime.function(ctx, package, name))
        .unwrap();
    let function = FunctionObject::try_from(function).unwrap();
    let implementation = runtime.builtin_implementation(ctx, function).unwrap();
    let arguments = BuiltinArgs::new(arguments);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = (implementation.function)(ctx, runtime, &arguments, &mut MultipleValues::new());
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    result
}

fn class_without_slots(runtime: &Runtime, ctx: &mut ThreadContext) -> Word {
    let nil = Word::NIL;
    ncl_clos::make_class(ctx, runtime, nil, nil, nil, nil).unwrap()
}

#[test]
fn allocate_instance_refuses_a_malformed_class_list_and_generation() {
    const NAME: &str = "ALLOCATE-INSTANCE";
    for kept in ["%CLOS-ALLOCATABLE-CLASSES", "%CLOS-CLASS-GENERATION"] {
        let (runtime, mut ctx) = setup();
        let class = class_without_slots(&runtime, &mut ctx);
        assert!(call(&runtime, &mut ctx, NAME, &[class]).is_ok());

        let class = class_without_slots(&runtime, &mut ctx);
        runtime.register_library_word(kept, NUMBER);
        let result = call(&runtime, &mut ctx, NAME, &[class]);
        assert_eq!(result, Err(ObjectError::TypeError), "{kept}");
    }
}

#[test]
fn allocate_instance_refuses_a_class_without_a_slot_vector() {
    const NAME: &str = "ALLOCATE-INSTANCE";
    let (runtime, mut ctx) = setup();
    let class = class_without_slots(&runtime, &mut ctx);
    ncl_object::simple_vector_set(&mut ctx, class, EFFECTIVE_SLOTS, NUMBER).unwrap();
    assert!(call(&runtime, &mut ctx, NAME, &[class]).is_err());
    assert!(call(&runtime, &mut ctx, NAME, &[]).is_err());
}

#[test]
fn call_next_method_refuses_missing_and_improper_arguments() {
    const NAME: &str = "%CLOS-CALL-NEXT-METHOD";
    let (runtime, mut ctx) = setup();
    for arguments in [
        [].as_slice(),
        &[NUMBER],
        &[NUMBER, NUMBER],
        &[NUMBER, Word::NIL, NUMBER],
    ] {
        let result = call(&runtime, &mut ctx, NAME, arguments);
        assert_eq!(result, Err(ObjectError::TypeError));
    }
    let result = call(&runtime, &mut ctx, NAME, &[Word::NIL, Word::NIL]);
    assert_eq!(result, Err(ObjectError::UndefinedFunction));
    let result = call(&runtime, &mut ctx, "%CLOS-NEXT-METHOD-P", &[]);
    assert_eq!(result, Err(ObjectError::TypeError));
}

#[test]
fn make_class_refuses_malformed_superclasses_and_slots() {
    let (runtime, mut ctx) = setup();
    let nil = Word::NIL;
    for (superclasses, slots) in [(NUMBER, nil), (nil, NUMBER)] {
        let result = ncl_clos::make_class(&mut ctx, &runtime, nil, superclasses, slots, nil);
        assert_eq!(result, Err(ObjectError::TypeError));
    }

    let improper = ncl_object::make_cons(&mut ctx, &runtime, nil, NUMBER).unwrap();
    let result = ncl_clos::make_class(&mut ctx, &runtime, nil, improper, nil, nil);
    assert_eq!(result, Err(ObjectError::TypeError));

    let superclass = class_without_slots(&runtime, &mut ctx);
    ncl_object::simple_vector_set(&mut ctx, superclass, EFFECTIVE_SLOTS, NUMBER).unwrap();
    let result = ncl_clos::make_class(&mut ctx, &runtime, nil, superclass, nil, nil);
    assert_eq!(result, Err(ObjectError::TypeError));

    assert_eq!(
        ncl_clos::class_name(&ctx, NUMBER),
        Err(ObjectError::TypeError)
    );
}

#[test]
fn a_vector_without_a_class_name_or_a_known_kind_is_not_a_class() {
    let (runtime, mut ctx) = setup();
    let unnamed = make_simple_vector(&mut ctx, &runtime, &[NUMBER; 4]).unwrap();
    let result = ncl_clos::is_class_metaobject(&mut ctx, &runtime, unnamed);
    assert_eq!(result, Ok(false));

    let class = class_without_slots(&runtime, &mut ctx);
    let result = ncl_clos::is_class_metaobject(&mut ctx, &runtime, class);
    assert_eq!(result, Ok(true));
    ncl_object::simple_vector_set(&mut ctx, class, KIND, NUMBER).unwrap();
    let result = ncl_clos::is_class_metaobject(&mut ctx, &runtime, class);
    assert_eq!(result, Ok(false));
}

fn instance_with_a_bound_slot(runtime: &Runtime, ctx: &mut ThreadContext) -> Word {
    let nil = Word::NIL;
    let slot = make_simple_vector(ctx, runtime, &[NUMBER]).unwrap();
    let slots = make_simple_vector(ctx, runtime, &[slot]).unwrap();
    let class = ncl_clos::make_class(ctx, runtime, nil, nil, slots, nil).unwrap();
    ncl_clos::make_instance(ctx, runtime, class, &[NUMBER]).unwrap()
}

#[test]
fn every_failed_allocation_of_the_object_protocol_is_reported() {
    type Prepare = fn(&Runtime, &mut ThreadContext) -> Word;
    let sweeps: [(&str, Prepare); 2] = [
        ("ALLOCATE-INSTANCE", class_without_slots),
        ("MAKE-LOAD-FORM-SAVING-SLOTS", instance_with_a_bound_slot),
    ];
    for (name, prepare) in sweeps {
        let failures = (0..ALLOCATION_LIMIT)
            .map_while(|count| {
                let (runtime, mut ctx) = setup();
                let argument = prepare(&runtime, &mut ctx);
                call_failing_after(&runtime, &mut ctx, name, &[argument], count).err()
            })
            .collect::<Vec<_>>();
        assert!((1..ALLOCATION_LIMIT).contains(&failures.len()), "{name}");
        assert!(failures.iter().all(|error| *error == EXHAUSTED), "{name}");
    }
}

#[test]
fn the_object_protocol_refuses_a_missing_argument() {
    for name in [
        "ENSURE-GENERIC-FUNCTION",
        "MAKE-INSTANCES-OBSOLETE",
        "MAKE-LOAD-FORM-SAVING-SLOTS",
    ] {
        let (runtime, mut ctx) = setup();
        let result = call(&runtime, &mut ctx, name, &[]);
        assert_eq!(result, Err(ObjectError::TypeError), "{name}");
    }
    let (runtime, mut ctx) = setup();
    let result = call(&runtime, &mut ctx, "MAKE-LOAD-FORM-SAVING-SLOTS", &[NUMBER]);
    assert_eq!(result, Err(ObjectError::TypeError));
}
