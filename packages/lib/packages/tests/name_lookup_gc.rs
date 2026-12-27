//! `FIND-SYMBOL` must not collect between reading its package and using it.

use ncl_lib_packages::register as register_package_builtins;
use ncl_object::{
    FunctionObject, ObjectError, Package, Runtime, ThreadContext, make_string, pop_root, push_root,
};

#[test]
fn find_symbol_reads_a_young_package_under_gc_stress() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    // A conservative scan of the test thread's stack would pin the package.
    ctx.thread_access().set_conservative_scan_for_test(false);
    register_package_builtins(&runtime, &mut ctx)?;
    let find = runtime
        .function(&mut ctx, "COMMON-LISP", "FIND-SYMBOL")
        .ok_or(ObjectError::UndefinedFunction)?;
    let mut find = find;
    let find_root = push_root(&mut ctx, &mut find);

    let mut package = runtime.ensure_package(&mut ctx, "GC-LOOKUP-PACKAGE")?;
    let package_root = push_root(&mut ctx, &mut package);
    let (mut symbol, _) = Package::from_word(package).intern(&mut ctx, &runtime, "PRESENT")?;
    let symbol_root = push_root(&mut ctx, &mut symbol);
    let mut name = make_string(&mut ctx, &runtime, &"PRESENT".chars().collect::<Vec<_>>())?;
    let name_root = push_root(&mut ctx, &mut name);

    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let found = runtime.call_builtin(&mut ctx, FunctionObject::try_from(find)?, &[name, package]);
    ctx.set_gc_stress(false);
    assert_eq!(found, Ok(symbol));

    assert!(pop_root(&mut ctx, name_root));
    assert!(pop_root(&mut ctx, symbol_root));
    assert!(pop_root(&mut ctx, package_root));
    assert!(pop_root(&mut ctx, find_root));
    Ok(())
}
