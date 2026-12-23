//! Regression for MAKE-ARRAY options held across `:element-type` expansion.

use ncl_arrays::array_row_major_ref;
use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, make_cons,
    make_string, string_length,
};

fn intern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: &str,
    name: &str,
) -> Result<HeapRootedWord, ObjectError> {
    let package = runtime.ensure_package(ctx, package)?;
    let (symbol, _) = Package::from_word(package).intern(ctx, runtime, name)?;
    HeapRootedWord::new(ctx, symbol)
}

#[test]
fn initial_element_stays_current_while_the_element_type_is_expanded() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_arrays::register(&runtime)?;

    // (OR FIXNUM STRING) takes the path that parses the specifier.
    let element_type = HeapRootedWord::new(&ctx, Word::NIL)?;
    for name in ["STRING", "FIXNUM", "OR"] {
        let symbol = intern(&mut ctx, &runtime, "COMMON-LISP", name)?;
        let cons = make_cons(&mut ctx, &runtime, symbol.get(), element_type.get())?;
        element_type.set(cons);
    }
    let initial_element_key = intern(&mut ctx, &runtime, "KEYWORD", "INITIAL-ELEMENT")?;
    let element_type_key = intern(&mut ctx, &runtime, "KEYWORD", "ELEMENT-TYPE")?;
    let element = make_string(&mut ctx, &runtime, &['a', 'b', 'c'])?;
    let element = HeapRootedWord::new(&ctx, element)?;
    let function = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-ARRAY")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function = FunctionObject::try_from(function).map_err(|_| ObjectError::TypeError)?;

    ctx.thread_access().set_conservative_scan_for_test(false);
    ctx.set_strict_forwarding(true);
    ctx.set_gc_stress(true);
    let array = runtime.call_builtin(
        &mut ctx,
        function,
        &[
            Word::fixnum(1),
            initial_element_key.get(),
            element.get(),
            element_type_key.get(),
            element_type.get(),
        ],
    );
    ctx.set_gc_stress(false);

    let stored = array_row_major_ref(&ctx, array?, 0)?;
    assert_eq!(stored, element.get());
    assert_eq!(string_length(&ctx, stored)?, 3);
    Ok(())
}
