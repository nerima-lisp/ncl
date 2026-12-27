//! Package operators given arguments that they reject, or too little storage.

use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, StorageCondition, ThreadContext, Word, cdr,
    make_cons, make_string,
};
use ncl_packages::PackageOperations;

const EXHAUSTED: ObjectError = ObjectError::Storage(StorageCondition::CapacityExceeded);
/// Bounds the sweep; one call allocates far less than this.
const ALLOCATION_LIMIT: usize = 1024;

fn start() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    Ok((runtime, ctx))
}

fn string(ctx: &mut ThreadContext, runtime: &Runtime, text: &str) -> Result<Word, ObjectError> {
    make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())
}

/// Call `name` with `args`, failing the allocation after `count` successful ones.
fn call(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
    args: &[Word],
    count: usize,
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", name)
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function)?;
    ctx.thread_access()
        .set_fail_allocation_after_for_test(count)?;
    let result = runtime.call_builtin(ctx, function, args);
    ctx.thread_access()
        .set_fail_allocation_after_for_test(usize::MAX)?;
    result
}

#[test]
fn make_package_makes_nothing_from_rejected_options() -> Result<(), ObjectError> {
    let stray = Word::fixnum(1);
    for (key, value) in [
        (Some("USE"), None),
        (None, Some(Word::NIL)),
        (Some("USE"), Some(stray)),
        (Some("DOCUMENTATION"), Some(stray)),
        (Some("UNKNOWN"), Some(Word::NIL)),
    ] {
        let (runtime, mut ctx) = start()?;
        let mut args = vec![string(&mut ctx, &runtime, "REJECTED")?];
        args.push(match key {
            Some(key) => string(&mut ctx, &runtime, key)?,
            None => stray,
        });
        args.extend(value);
        assert_eq!(
            call(&mut ctx, &runtime, "MAKE-PACKAGE", &args, usize::MAX),
            Err(ObjectError::TypeError),
            "{key:?} {value:?}"
        );
        assert_eq!(runtime.find_package(&ctx, "REJECTED"), None, "{key:?}");
    }
    Ok(())
}

#[test]
fn use_package_uses_nothing_when_one_designator_names_no_package() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let target = Package::from_word(runtime.ensure_package(&mut ctx, "TARGET")?);
    runtime.ensure_package(&mut ctx, "USED")?;
    let absent = string(&mut ctx, &runtime, "ABSENT")?;
    let names = make_cons(&mut ctx, &runtime, absent, Word::NIL)?;
    let present = string(&mut ctx, &runtime, "USED")?;
    let names = make_cons(&mut ctx, &runtime, present, names)?;
    let args = [names, target.as_word()];
    let result = call(&mut ctx, &runtime, "USE-PACKAGE", &args, usize::MAX);
    assert_eq!(result, Err(ObjectError::TypeError));
    assert_eq!(target.use_list(&ctx)?, Word::NIL);
    Ok(())
}

#[test]
fn unexport_changes_nothing_when_rejected() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let home = Package::from_word(runtime.ensure_package(&mut ctx, "HOME")?);
    let other = Package::from_word(runtime.ensure_package(&mut ctx, "OTHER")?);
    let symbol = home.intern(&mut ctx, &runtime, "SYMBOL")?.0;
    let name = string(&mut ctx, &runtime, "SYMBOL")?;
    home.export(&mut ctx, &runtime, name)?;
    let exported = home.find_symbol(&mut ctx, name)?;

    let args = [symbol, other.as_word()];
    assert_eq!(
        call(&mut ctx, &runtime, "UNEXPORT", &args, usize::MAX),
        Err(ObjectError::PackageConflict)
    );
    home.set_locked(&mut ctx, true)?;
    let args = [symbol, home.as_word()];
    assert_eq!(
        call(&mut ctx, &runtime, "UNEXPORT", &args, usize::MAX),
        Err(ObjectError::TypeError)
    );
    assert_eq!(home.find_symbol(&mut ctx, name)?, exported);
    Ok(())
}

#[test]
fn copied_nicknames_report_each_failed_allocation() -> Result<(), ObjectError> {
    for operator in ["RENAME-PACKAGE", "MAKE-PACKAGE"] {
        let mut failures = 0;
        for count in 0..ALLOCATION_LIMIT {
            let (runtime, mut ctx) = start()?;
            runtime.ensure_package(&mut ctx, "OLD")?;
            let nickname = Word::character(u32::from('N'));
            let nicknames = make_cons(&mut ctx, &runtime, nickname, Word::NIL)?;
            let (first, second) = if operator == "MAKE-PACKAGE" {
                ("NEW", "NICKNAMES")
            } else {
                ("OLD", "NEW")
            };
            let first = string(&mut ctx, &runtime, first)?;
            let second = string(&mut ctx, &runtime, second)?;
            let args = [first, second, nicknames];
            match call(&mut ctx, &runtime, operator, &args, count) {
                Ok(package) => {
                    assert_eq!(runtime.find_package(&ctx, "NEW"), Some(package));
                    assert_eq!(runtime.find_package(&ctx, "N"), Some(package));
                    let nicknames = Package::from_word(package).nicknames(&ctx)?;
                    assert_eq!(cdr(&ctx, nicknames)?, Word::NIL, "{operator}");
                    break;
                }
                Err(error) => assert_eq!(error, EXHAUSTED, "{operator} {count}"),
            }
            failures += 1;
        }
        assert!((1..ALLOCATION_LIMIT).contains(&failures), "{operator}");
    }
    Ok(())
}
