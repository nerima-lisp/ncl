//! `UNINTERN` acts on the symbol it is given, not on another symbol of the same name.

use ncl_object::{
    FunctionObject, HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, get,
    make_string, package, put, symbol_name, symbol_offset, widetag,
};
use ncl_packages::{PackageListOperations, PackageOperations};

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

#[test]
fn unintern_preserves_an_inherited_symbol() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    let home = runtime.ensure_package(&mut ctx, "INHERITED-HOME")?;
    let home = HeapRootedWord::new(&ctx, home)?;
    let user = runtime.ensure_package(&mut ctx, "INHERITED-USER")?;
    let user = HeapRootedWord::new(&ctx, user)?;
    let symbol = Package::from_word(home.get())
        .intern(&mut ctx, &runtime, "INHERITED")?
        .0;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let name = make_string(
        &mut ctx,
        &runtime,
        &['I', 'N', 'H', 'E', 'R', 'I', 'T', 'E', 'D'],
    )?;
    let name = HeapRootedWord::new(&ctx, name)?;
    Package::from_word(home.get()).export(&mut ctx, &runtime, name.get())?;
    Package::from_word(user.get()).use_package(&mut ctx, &runtime, home.get())?;
    assert_eq!(
        unintern(&mut ctx, &runtime, symbol.get(), user.get())?,
        Word::NIL
    );
    assert_eq!(
        Package::from_word(user.get())
            .find_symbol(&mut ctx, name.get())?
            .map(|(found, _)| found),
        Some(symbol.get())
    );
    Ok(())
}

#[test]
fn package_operations_reject_invalid_names() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    let find = runtime
        .function(&mut ctx, "COMMON-LISP", "FIND-PACKAGE")
        .ok_or(ObjectError::UndefinedFunction)?;
    assert_eq!(
        runtime.call_builtin(
            &mut ctx,
            FunctionObject::try_from(find)?,
            &[Word::fixnum(7)]
        ),
        Err(ObjectError::TypeError)
    );
    ctx.take_pending_condition();
    let home = runtime.ensure_package(&mut ctx, "DAMAGED-NAME")?;
    let home = HeapRootedWord::new(&ctx, home)?;
    let symbol = Package::from_word(home.get())
        .intern(&mut ctx, &runtime, "SYMBOL")?
        .0;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let name = HeapRootedWord::new(&ctx, symbol_name(&ctx, symbol.get())?)?;
    put(&mut ctx, symbol.get(), symbol_offset::NAME, Word::TRUE)?;
    let result = unintern(&mut ctx, &runtime, symbol.get(), home.get());
    put(&mut ctx, symbol.get(), symbol_offset::NAME, name.get())?;
    assert!(result.is_err());
    assert_eq!(
        Package::from_word(home.get())
            .find_symbol_by_name(&mut ctx, "SYMBOL")?
            .map(|(found, _)| found),
        Some(symbol.get())
    );
    Ok(())
}

#[test]
fn unintern_rejects_a_damaged_package_table() -> Result<(), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    ncl_lib_packages::register(&runtime, &mut ctx)?;
    let home = runtime.ensure_package(&mut ctx, "DAMAGED-TABLE")?;
    let home = HeapRootedWord::new(&ctx, home)?;
    let symbol = Package::from_word(home.get())
        .intern(&mut ctx, &runtime, "SYMBOL")?
        .0;
    let symbol = HeapRootedWord::new(&ctx, symbol)?;
    let table = get(&ctx, home.get(), widetag::PACKAGE, package::INTERNAL)?;
    let table = HeapRootedWord::new(&ctx, table)?;
    put(&mut ctx, home.get(), package::INTERNAL, Word::TRUE)?;
    let result = unintern(&mut ctx, &runtime, symbol.get(), home.get());
    put(&mut ctx, home.get(), package::INTERNAL, table.get())?;
    assert!(result.is_err());
    assert_eq!(
        Package::from_word(home.get())
            .find_symbol_by_name(&mut ctx, "SYMBOL")?
            .map(|(found, _)| found),
        Some(symbol.get())
    );
    Ok(())
}
