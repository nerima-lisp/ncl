//! `MAKE-PACKAGE` reports every failed allocation.

use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, StorageCondition, ThreadContext, Word,
    make_cons, make_string, pop_root, push_root,
};

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds the sweep; one call allocates far less than this.
const ALLOCATION_LIMIT: usize = 1024;

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

fn keyword(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Word, ObjectError> {
    let package = runtime.ensure_package(ctx, "KEYWORD")?;
    Ok(Package::from_word(package).intern(ctx, runtime, name)?.0)
}

/// Call `MAKE-PACKAGE` with every option while the allocation `count` fails.
fn attempt(count: usize) -> Result<Result<Word, ObjectError>, ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;

    let mut args = [Word::NIL; 7];
    let tokens = args
        .iter_mut()
        .map(|slot| push_root(&mut ctx, slot))
        .collect::<Vec<_>>();
    args[0] = string(&mut ctx, &runtime, "SWEPT")?;
    args[1] = keyword(&mut ctx, &runtime, "NICKNAMES")?;
    args[2] = string(&mut ctx, &runtime, "SWEPT-NICKNAME")?;
    args[2] = make_cons(&mut ctx, &runtime, args[2], Word::NIL)?;
    args[3] = keyword(&mut ctx, &runtime, "USE")?;
    args[4] = string(&mut ctx, &runtime, "COMMON-LISP")?;
    args[4] = make_cons(&mut ctx, &runtime, args[4], Word::NIL)?;
    args[5] = keyword(&mut ctx, &runtime, "DOCUMENTATION")?;
    args[6] = string(&mut ctx, &runtime, "swept")?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-PACKAGE")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;

    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = runtime.call_builtin(&mut ctx, function, &args);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    for token in tokens.into_iter().rev() {
        assert!(pop_root(&mut ctx, token));
    }
    Ok(result)
}

#[test]
fn make_package_reports_each_failed_allocation() -> Result<(), ObjectError> {
    for count in 0..ALLOCATION_LIMIT {
        match attempt(count)? {
            Ok(_) => {
                assert!(count > 0);
                return Ok(());
            }
            Err(error) => assert_eq!(error, EXHAUSTED, "allocation {count}"),
        }
    }
    panic!("MAKE-PACKAGE never succeeded");
}
