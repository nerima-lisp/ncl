//! `COPY-SYMBOL` must read its source again after allocating the copy.

use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word,
    make_string, symbol_plist,
};

#[test]
fn copy_symbol_copies_the_properties_of_a_young_symbol() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    let package = runtime.ensure_package(&mut ctx, "GC-COPY-PACKAGE")?;
    let (source, _) = Package::from_word(package).intern(&mut ctx, &runtime, "SOURCE")?;
    let source = HeapRootedWord::new(&ctx, source)?;
    let plist = make_string(&mut ctx, &runtime, &['p'])?;
    let plist = HeapRootedWord::new(&ctx, plist)?;
    ctx.write_object_slot(source.get(), ncl_object::symbol_offset::PLIST, plist.get())?;
    let copy = runtime
        .function(&mut ctx, "COMMON-LISP", "COPY-SYMBOL")
        .ok_or(ObjectError::UndefinedFunction)?;
    let copy = FunctionObject::try_from(copy)?;

    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let copied = runtime.call_builtin(&mut ctx, copy, &[source.get(), Word::TRUE]);
    ctx.set_gc_stress(false);

    assert_eq!(symbol_plist(&ctx, copied?)?, plist.get());
    Ok(())
}
