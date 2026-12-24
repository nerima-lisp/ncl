//! Shadowing over inherited symbols and the name conflicts that removing a symbol reveals.

use ncl_object::{
    FindStatus, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr, make_string,
    symbol_package,
};
use ncl_packages::{PackageListOperations, PackageOperations};

fn start() -> Result<(Runtime, ThreadContext), ObjectError> {
    let runtime = Runtime::new()?;
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime)?;
    Ok((runtime, ctx))
}

fn package(ctx: &mut ThreadContext, runtime: &Runtime, name: &str) -> Result<Package, ObjectError> {
    runtime.ensure_package(ctx, name).map(Package::from_word)
}

fn members(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut result = Vec::new();
    while list != Word::NIL {
        result.push(car(ctx, list)?);
        list = cdr(ctx, list)?;
    }
    Ok(result)
}

/// A package using one package per entry of `exporters`, each exporting its own `FOO`.
fn user_of_exporters(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    exporters: &[&str],
) -> Result<(Package, Word, Vec<Word>), ObjectError> {
    let name = make_string(ctx, runtime, &['F', 'O', 'O'])?;
    let user = package(ctx, runtime, "CONFLICT-USER")?;
    let mut symbols = Vec::new();
    for exporter in exporters {
        let source = package(ctx, runtime, exporter)?;
        symbols.push(source.intern(ctx, runtime, "FOO")?.0);
        source.export(ctx, runtime, name)?;
        user.use_package(ctx, runtime, source.as_word())?;
    }
    Ok((user, name, symbols))
}

#[test]
fn shadow_replaces_an_inherited_symbol_with_a_new_one() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let (user, name, inherited) = user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE"])?;
    assert_eq!(
        user.find_symbol(&mut ctx, name)?,
        inherited
            .first()
            .map(|symbol| (*symbol, FindStatus::Inherited))
    );

    user.shadow(&mut ctx, &runtime, name)?;
    let (shadow, status) = user
        .find_symbol(&mut ctx, name)?
        .ok_or(ObjectError::Layout)?;
    assert_eq!(status, FindStatus::Internal);
    assert!(!inherited.contains(&shadow));
    assert_eq!(symbol_package(&ctx, shadow)?, user.as_word());

    user.shadow(&mut ctx, &runtime, name)?;
    let shadowing = user.shadowing_symbols(&ctx)?;
    assert_eq!(members(&ctx, shadowing)?, [shadow]);
    Ok(())
}

#[test]
fn unintern_rejects_revealing_two_inherited_symbols() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O'])?;
    package(&mut ctx, &runtime, "CONFLICT-USER")?.shadow(&mut ctx, &runtime, name)?;
    let (user, name, _) = user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE", "CONFLICT-TWO"])?;
    let shadow = user.find_symbol(&mut ctx, name)?;

    assert_eq!(
        user.unintern(&mut ctx, &runtime, name),
        Err(ObjectError::PackageConflict)
    );
    assert_eq!(user.find_symbol(&mut ctx, name)?, shadow);
    let shadowing = user.shadowing_symbols(&ctx)?;
    assert_eq!(members(&ctx, shadowing)?.len(), 1);
    Ok(())
}

#[test]
fn unintern_reveals_the_one_symbol_that_every_used_package_exports() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let (user, name, symbols) = user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE"])?;
    let symbol = symbols.first().copied().ok_or(ObjectError::Layout)?;
    let second = package(&mut ctx, &runtime, "CONFLICT-TWO")?;
    second.import(&mut ctx, &runtime, name, symbol)?;
    second.export(&mut ctx, &runtime, name)?;
    user.use_package(&mut ctx, &runtime, second.as_word())?;
    let silent = package(&mut ctx, &runtime, "CONFLICT-SILENT")?;
    user.use_package(&mut ctx, &runtime, silent.as_word())?;
    user.shadow(&mut ctx, &runtime, name)?;

    assert!(user.unintern(&mut ctx, &runtime, name)?);
    assert_eq!(
        user.find_symbol(&mut ctx, name)?,
        Some((symbol, FindStatus::Inherited))
    );
    assert_eq!(user.shadowing_symbols(&ctx)?, Word::NIL);
    Ok(())
}

#[test]
fn shadowing_import_replaces_a_shadowing_symbol_that_hides_a_conflict() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O'])?;
    package(&mut ctx, &runtime, "CONFLICT-USER")?.shadow(&mut ctx, &runtime, name)?;
    let (user, name, symbols) =
        user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE", "CONFLICT-TWO"])?;
    let chosen = symbols.first().copied().ok_or(ObjectError::Layout)?;

    user.shadowing_import(&mut ctx, &runtime, chosen)?;
    assert_eq!(
        user.find_symbol(&mut ctx, name)?,
        Some((chosen, FindStatus::Internal))
    );
    let shadowing = user.shadowing_symbols(&ctx)?;
    assert_eq!(members(&ctx, shadowing)?, [chosen]);
    Ok(())
}
