//! A DEFCLASS that runs out of memory reports the exhausted storage.

#![expect(clippy::unwrap_used, reason = "Tests assert on builtin registration.")]

use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, StorageCondition, ThreadContext, Word, make_cons,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds the sweep, far above the allocations of one definition.
const ALLOCATION_LIMIT: usize = 8192;

/// Defines a class whose superclass has no definition yet, in a fresh runtime
/// whose allocation number `count` fails.
fn define_before_the_superclass(count: usize) -> Result<Word, ObjectError> {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();
    let package = runtime.find_package(&ctx, "COMMON-LISP").unwrap();
    let package = Package::from_word(package);
    let mut name = package.intern(&mut ctx, &runtime, "NCL-SWEEP-CLASS")?.0;
    let name_token = ncl_object::push_root(&mut ctx, &mut name);
    let parent = package.intern(&mut ctx, &runtime, "NCL-SWEEP-PARENT")?.0;
    let mut supers = make_cons(&mut ctx, &runtime, parent, Word::NIL)?;
    let supers_token = ncl_object::push_root(&mut ctx, &mut supers);
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "%CLOS-DEFINE-CLASS")
        .unwrap();
    let function = FunctionObject::try_from(function)?;

    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = runtime.call_builtin(&mut ctx, function, &[name, supers, Word::NIL]);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;

    assert!(ncl_object::pop_root(&mut ctx, supers_token));
    assert!(ncl_object::pop_root(&mut ctx, name_token));
    result
}

#[test]
fn every_failed_allocation_of_a_forward_referencing_defclass_is_reported() {
    for count in 0..ALLOCATION_LIMIT {
        match define_before_the_superclass(count) {
            Ok(value) => {
                assert_eq!(value, Word::NIL);
                assert!(count > 0, "the definition allocates nothing");
                return;
            }
            Err(error) => assert_eq!(error, EXHAUSTED, "at allocation {count}"),
        }
    }
    panic!("the definition never succeeded");
}
