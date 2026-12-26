//! ALLOCATE-INSTANCE and CALL-NEXT-METHOD refuse malformed words.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin registration.")]

use ncl_object::{
    BuiltinArgs, FunctionObject, MultipleValues, ObjectError, Runtime, ThreadContext, Word,
};

/// Neither a list nor a vector.
const NUMBER: Word = Word::fixnum(5);
/// The field of a class with the vector of its effective slots.
const EFFECTIVE_SLOTS: usize = 4;

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime).unwrap();
    (runtime, ctx)
}

fn call(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    name: &str,
    arguments: &[Word],
) -> Result<Word, ObjectError> {
    let function = ["COMMON-LISP", "NCL-EXT"]
        .iter()
        .find_map(|package| runtime.function(ctx, package, name))
        .unwrap();
    let function = FunctionObject::try_from(function).unwrap();
    let implementation = runtime.builtin_implementation(ctx, function).unwrap();
    let arguments = BuiltinArgs::new(arguments);
    (implementation.function)(ctx, runtime, &arguments, &mut MultipleValues::new())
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
