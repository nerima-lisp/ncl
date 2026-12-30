//! `UNINTERN` acts on the symbol it is given, not on another symbol of the same name.

use ncl_object::{FunctionObject, ObjectError, Package, Runtime, ThreadContext, Word, make_string};

fn unintern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    symbol: Word,
    package: Word,
) -> Result<Word, ObjectError> {
    let function = runtime
        .function(ctx, "COMMON-LISP", "UNINTERN")
        .ok_or(ObjectError::UndefinedFunction)?;
    runtime.call_builtin(ctx, FunctionObject::try_from(function)?, &[symbol, package])
}

#[test]
fn unintern_ignores_a_symbol_that_only_shares_the_name() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    let packagep = runtime
        .function(&mut ctx, "COMMON-LISP", "PACKAGEP")
        .ok_or(ObjectError::UndefinedFunction)?;
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            FunctionObject::try_from(packagep)?,
            &[Word::fixnum(1)]
        )?,
        Word::NIL
    );
    let home = runtime.ensure_package(&mut ctx, "IDENTITY-HOME")?;
    let other = runtime.ensure_package(&mut ctx, "IDENTITY-OTHER")?;
    let (kept, _) = Package::from_word(home).intern(&mut ctx, &runtime, "FOO")?;
    let (foreign, _) = Package::from_word(other).intern(&mut ctx, &runtime, "FOO")?;

    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O'])?;
    assert_eq!(
        unintern(&mut ctx, &runtime, name, home),
        Err(ObjectError::TypeError)
    );
    assert_eq!(
        Package::from_word(home)
            .find_symbol_by_name(&mut ctx, "FOO")?
            .map(|(symbol, _)| symbol),
        Some(kept)
    );

    assert_eq!(unintern(&mut ctx, &runtime, foreign, home)?, Word::NIL);
    let found = Package::from_word(home).find_symbol_by_name(&mut ctx, "FOO")?;
    assert_eq!(found.map(|(symbol, _)| symbol), Some(kept));

    assert_eq!(unintern(&mut ctx, &runtime, kept, home)?, Word::TRUE);
    let found = Package::from_word(home).find_symbol_by_name(&mut ctx, "FOO")?;
    assert_eq!(found, None);
    Ok(())
}
