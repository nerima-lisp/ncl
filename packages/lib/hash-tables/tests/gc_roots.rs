//! `(SETF GETHASH)` returns the value as it is after the table has grown.

use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Runtime, ThreadContext, Word, make_string,
};

#[test]
fn gethash_set_returns_the_current_value_while_the_table_grows() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_hash_tables::register(&runtime, &mut ctx)?;
    let make = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-HASH-TABLE")
        .ok_or(ObjectError::UndefinedFunction)?;
    let table = runtime.call_builtin(&mut ctx, FunctionObject::try_from(make)?, &[])?;
    let table = HeapRootedWord::new(&ctx, table)?;
    let set = runtime
        .function(&mut ctx, "NCL-EXT", "GETHASH-SET")
        .ok_or(ObjectError::UndefinedFunction)?;
    let set = HeapRootedWord::new(&ctx, set)?;

    for key in 0..64 {
        let value = make_string(&mut ctx, &runtime, &['v'])?;
        let value = HeapRootedWord::new(&ctx, value)?;
        let function = FunctionObject::try_from(set.get())?;
        ctx.thread_access().set_conservative_scan_for_test(false);
        ctx.set_strict_forwarding(true);
        ctx.set_gc_stress(true);
        let stored = runtime.call_builtin(
            &mut ctx,
            function,
            &[Word::fixnum(key), table.get(), value.get()],
        );
        ctx.set_gc_stress(false);
        ctx.thread_access().set_conservative_scan_for_test(true);
        assert_eq!(stored, Ok(value.get()), "key {key}");
    }
    Ok(())
}
