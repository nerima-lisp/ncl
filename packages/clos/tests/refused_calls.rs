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

#[test]
fn class_of_rechecks_the_metaclass_after_registry_and_kind_changes() {
    let (runtime, mut ctx) = setup();
    let class = class_without_slots(&runtime, &mut ctx);
    let class = ncl_object::HeapRootedWord::new(&ctx, class).unwrap();
    let standard = runtime.class(&mut ctx, "STANDARD-CLASS").unwrap();
    let standard = ncl_object::HeapRootedWord::new(&ctx, standard).unwrap();
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Ok(standard.get())
    );
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Ok(standard.get())
    );

    ncl_object::simple_vector_set(&mut ctx, class.get(), KIND, Word::fixnum(1)).unwrap();
    let structure = runtime.class(&mut ctx, "STRUCTURE-CLASS").unwrap();
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Ok(structure)
    );
    ncl_object::simple_vector_set(&mut ctx, class.get(), KIND, Word::NIL).unwrap();

    let replacement = class_without_slots(&runtime, &mut ctx);
    let replacement = ncl_object::HeapRootedWord::new(&ctx, replacement).unwrap();
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Ok(standard.get())
    );
    runtime
        .define_class(&mut ctx, "STANDARD-CLASS", replacement.get())
        .unwrap();
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Ok(replacement.get())
    );
    ncl_object::simple_vector_set(&mut ctx, class.get(), KIND, Word::fixnum(0)).unwrap();
    let builtin = runtime.class(&mut ctx, "BUILT-IN-CLASS").unwrap();
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Ok(builtin)
    );
    ncl_object::simple_vector_set(&mut ctx, class.get(), KIND, NUMBER).unwrap();
    assert_ne!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()).unwrap(),
        replacement.get()
    );
    ncl_object::simple_vector_set(&mut ctx, class.get(), KIND, Word::NIL).unwrap();
    runtime
        .define_class(&mut ctx, "STANDARD-CLASS", Word::UNBOUND)
        .unwrap();
    assert_eq!(
        ncl_clos::class_of(&mut ctx, &runtime, class.get()),
        Err(ObjectError::Layout)
    );
}

#[test]
fn a_failed_metaclass_cache_allocation_keeps_class_of_working() {
    let (runtime, mut ctx) = setup();
    let class = class_without_slots(&runtime, &mut ctx);
    let class = ncl_object::HeapRootedWord::new(&ctx, class).unwrap();
    let metaclass = runtime.class(&mut ctx, "STANDARD-CLASS").unwrap();
    let metaclass = ncl_object::HeapRootedWord::new(&ctx, metaclass).unwrap();
    ctx.thread_access()
        .set_fail_allocation_after_for_test(0)
        .unwrap();
    let result = ncl_clos::class_of(&mut ctx, &runtime, class.get());
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .unwrap();
    assert_eq!(result, Ok(metaclass.get()));
}

#[test]
fn class_memo_computes_for_an_invalid_class_without_storing_it() {
    let (runtime, mut ctx) = setup();
    let mut scope = ncl_object::Scope::new(&mut ctx);
    let class = scope.root(ncl_object::Local::from_word(NUMBER));
    let mut calls = 0;
    for _ in 0..2 {
        let value = ncl_clos::class_memo(
            &mut scope,
            &runtime,
            "%TEST-INVALID-CLASS-MEMO",
            &[],
            class,
            |scope| {
                calls += 1;
                Ok(scope.root(ncl_object::Local::from_word(Word::TRUE)))
            },
        )
        .unwrap();
        assert_eq!(scope.get(value).as_word(), Word::TRUE);
    }
    assert_eq!(calls, 2);
}

#[test]
fn class_memo_rejects_a_malformed_generation_before_computing() {
    let (runtime, mut ctx) = setup();
    let class = class_without_slots(&runtime, &mut ctx);
    runtime.register_library_word("%CLOS-CLASS-GENERATION", NUMBER);
    let mut scope = ncl_object::Scope::new(&mut ctx);
    let class = scope.root(ncl_object::Local::from_word(class));
    let mut calls = 0;
    let result = ncl_clos::class_memo(
        &mut scope,
        &runtime,
        "%TEST-GENERATION",
        &[],
        class,
        |scope| {
            calls += 1;
            Ok(scope.root(ncl_object::Local::from_word(Word::TRUE)))
        },
    );
    assert!(matches!(result, Err(ObjectError::TypeError)));
    assert_eq!(calls, 0);
}

#[test]
fn class_memo_rejects_a_malformed_memo_property_before_computing() {
    let (runtime, mut ctx) = setup();
    let class = class_without_slots(&runtime, &mut ctx);
    let mut scope = ncl_object::Scope::new(&mut ctx);
    let class = scope.root(ncl_object::Local::from_word(class));
    let key = scope.intern(&runtime, "NCL", "%TEST-BROKEN-MEMO").unwrap();
    let key = scope.get(key).as_word();
    ncl_object::set_symbol_plist(scope.context_mut(), key, NUMBER).unwrap();
    let mut calls = 0;
    let result = ncl_clos::class_memo(
        &mut scope,
        &runtime,
        "%TEST-BROKEN-MEMO",
        &[],
        class,
        |scope| {
            calls += 1;
            Ok(scope.root(ncl_object::Local::from_word(Word::TRUE)))
        },
    );
    assert!(matches!(result, Err(ObjectError::TypeError)));
    assert_eq!(calls, 0);
}

#[test]
fn initialization_arguments_reject_an_odd_list_and_unknown_key() {
    let (runtime, mut ctx) = setup();
    let mut scope = ncl_object::Scope::new(&mut ctx);
    let accepted = scope.root(ncl_object::Local::from_word(Word::NIL));
    let odd = scope.root_many(&[ncl_object::Local::from_word(NUMBER)]);
    assert!(
        ncl_clos::check_initialization_arguments(&mut scope, &runtime, &odd, accepted).is_err()
    );
    let pair = scope.root_many(&[
        ncl_object::Local::from_word(NUMBER),
        ncl_object::Local::from_word(Word::TRUE),
    ]);
    assert!(
        ncl_clos::check_initialization_arguments(&mut scope, &runtime, &pair, accepted).is_err()
    );
    let any = scope.root(ncl_object::Local::from_word(Word::TRUE));
    assert!(ncl_clos::check_initialization_arguments(&mut scope, &runtime, &pair, any).is_ok());
}

#[test]
fn dispatch_and_method_registration_reject_malformed_arguments() {
    let (runtime, mut ctx) = setup();
    for arguments in [
        [].as_slice(),
        &[NUMBER],
        &[NUMBER, NUMBER],
        &[NUMBER, Word::NIL],
    ] {
        assert!(call(&runtime, &mut ctx, "%CLOS-DISPATCH", arguments).is_err());
    }
    for arguments in [
        [].as_slice(),
        &[NUMBER],
        &[NUMBER, NUMBER],
        &[NUMBER, NUMBER, NUMBER],
    ] {
        assert!(call(&runtime, &mut ctx, "%CLOS-ADD-METHOD", arguments).is_err());
    }
    let package = runtime.find_package(&ctx, "NCL").unwrap();
    let (name, _) = ncl_object::Package::from_word(package)
        .intern(&mut ctx, &runtime, "NO-SUCH-GENERIC")
        .unwrap();
    assert_eq!(
        call(&runtime, &mut ctx, "%CLOS-DISPATCH", &[name, Word::NIL]),
        Err(ObjectError::UndefinedFunction)
    );
}

fn instance_with_a_bound_slot(runtime: &Runtime, ctx: &mut ThreadContext) -> Word {
    let nil = Word::NIL;
    let slot = make_simple_vector(ctx, runtime, &[NUMBER]).unwrap();
    let slots = make_simple_vector(ctx, runtime, &[slot]).unwrap();
    let class = ncl_clos::make_class(ctx, runtime, nil, nil, slots, nil).unwrap();
    ncl_clos::make_instance(ctx, runtime, class, &[NUMBER]).unwrap()
}

#[test]
fn allocate_instance_survives_an_optional_metaclass_cache_allocation_failure() {
    let (runtime, mut ctx) = setup();
    let class = class_without_slots(&runtime, &mut ctx);
    assert!(runtime.library_word("%CLOS-OBJECT-METACLASS").is_none());
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "ALLOCATE-INSTANCE")
        .unwrap();
    let function = FunctionObject::try_from(function).unwrap();
    let implementation = runtime.builtin_implementation(&ctx, function).unwrap();
    ctx.thread_access()
        .set_fail_allocation_after_for_test(0)
        .unwrap();
    let result = (implementation.function)(
        &mut ctx,
        &runtime,
        &BuiltinArgs::new(&[class]),
        &mut MultipleValues::new(),
    );
    let probe = make_simple_vector(&mut ctx, &runtime, &[]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)
        .unwrap();
    assert!(result.is_ok());
    assert!(probe.is_ok());
    assert!(runtime.library_word("%CLOS-OBJECT-METACLASS").is_some());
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
                match call_failing_after(&runtime, &mut ctx, name, &[argument], count) {
                    Ok(_) if name == "ALLOCATE-INSTANCE" && count == 0 => Some(None),
                    Ok(_) => None,
                    Err(error) => Some(Some(error)),
                }
            })
            .flatten()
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
