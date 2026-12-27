//! `MAKE-SYMBOL` rejects a non-string and reports an exhausted heap.

use ncl_object::{
    FunctionObject, ObjectError, Runtime, ThreadContext, Word, make_cons, make_string, pop_root,
    push_root,
};

#[test]
fn make_symbol_fails_for_a_non_string_and_on_an_exhausted_heap() -> Result<(), ObjectError> {
    let mut config = Runtime::new()?.gc_config();
    config.dynamic_space_size = 8 << 20;
    let runtime = Runtime::with_config(config)?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;

    let mut function = runtime
        .function(&mut ctx, "COMMON-LISP", "MAKE-SYMBOL")
        .ok_or(ObjectError::UndefinedFunction)?;
    let function_root = push_root(&mut ctx, &mut function);
    let mut name = make_string(&mut ctx, &runtime, &['N'; 4096])?;
    let name_root = push_root(&mut ctx, &mut name);
    let builtin = FunctionObject::try_from(function)?;
    assert!(runtime.call_builtin(&mut ctx, builtin, &[name]).is_ok());
    assert!(
        runtime
            .call_builtin(&mut ctx, builtin, &[Word::fixnum(1)])
            .is_err()
    );
    let mut chain = Word::NIL;
    let chain_root = push_root(&mut ctx, &mut chain);
    while let Ok(next) = make_cons(&mut ctx, &runtime, Word::NIL, chain) {
        chain = next;
    }

    let function = FunctionObject::try_from(function)?;
    assert!(runtime.call_builtin(&mut ctx, function, &[name]).is_err());

    assert!(pop_root(&mut ctx, chain_root));
    assert!(pop_root(&mut ctx, name_root));
    assert!(pop_root(&mut ctx, function_root));
    Ok(())
}
