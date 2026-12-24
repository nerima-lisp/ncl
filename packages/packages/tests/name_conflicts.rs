//! Shadowing over inherited symbols, and finding the name conflicts an operation would cause.

use ncl_object::{
    FindStatus, ObjectError, Package, Runtime, ThreadContext, Word, car, cdr, make_string,
    symbol_package,
};
use ncl_packages::{PackageConflicts, PackageListOperations, PackageOperations};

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

#[test]
fn using_a_package_conflicts_only_with_symbols_that_are_not_shadowing() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let (user, name, inherited) = user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE"])?;
    let second = package(&mut ctx, &runtime, "CONFLICT-TWO")?;
    second.intern(&mut ctx, &runtime, "FOO")?;
    assert!(
        user.symbols_in_conflict(&mut ctx, second.as_word())?
            .is_empty()
    );

    second.export(&mut ctx, &runtime, name)?;
    assert_eq!(
        user.symbols_in_conflict(&mut ctx, second.as_word())?,
        inherited
    );

    let kept = inherited.first().copied().ok_or(ObjectError::Layout)?;
    user.shadowing_import(&mut ctx, &runtime, kept)?;
    assert!(
        user.symbols_in_conflict(&mut ctx, second.as_word())?
            .is_empty()
    );
    Ok(())
}

#[test]
fn a_package_in_use_causes_no_new_conflict() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let (user, _, _) = user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE", "CONFLICT-TWO"])?;
    for exporter in ["CONFLICT-ONE", "CONFLICT-TWO"] {
        let exporter = package(&mut ctx, &runtime, exporter)?;
        assert!(
            user.symbols_in_conflict(&mut ctx, exporter.as_word())?
                .is_empty()
        );
    }
    Ok(())
}

#[test]
fn exporting_conflicts_in_the_users_that_see_another_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O'])?;
    let source = package(&mut ctx, &runtime, "CONFLICT-SOURCE")?;
    let symbol = source.intern(&mut ctx, &runtime, "FOO")?.0;
    let unaware = package(&mut ctx, &runtime, "CONFLICT-UNAWARE")?;
    let shadowing = package(&mut ctx, &runtime, "CONFLICT-SHADOWING")?;
    shadowing.shadow(&mut ctx, &runtime, name)?;
    let conflicting = package(&mut ctx, &runtime, "CONFLICT-USER")?;
    let other = conflicting.intern(&mut ctx, &runtime, "FOO")?.0;
    for user in [unaware, shadowing, conflicting] {
        user.use_package(&mut ctx, &runtime, source.as_word())?;
    }

    assert_eq!(
        source.users_in_conflict(&mut ctx, name, symbol)?,
        [(conflicting.as_word(), other)]
    );
    assert_eq!(
        source.export(&mut ctx, &runtime, name),
        Err(ObjectError::PackageConflict)
    );

    conflicting.shadow(&mut ctx, &runtime, name)?;
    assert!(source.export(&mut ctx, &runtime, name)?);
    conflicting.unintern(&mut ctx, &runtime, name)?;
    assert_eq!(
        conflicting.find_symbol(&mut ctx, name)?,
        Some((symbol, FindStatus::Inherited))
    );
    assert!(source.export(&mut ctx, &runtime, name)?);
    Ok(())
}

#[test]
fn replacing_an_exported_symbol_conflicts_only_with_another_source() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let (user, name, inherited) = user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE"])?;
    let source = package(&mut ctx, &runtime, "CONFLICT-ONE")?;
    let other = package(&mut ctx, &runtime, "CONFLICT-OTHER")?;
    let symbol = other.intern(&mut ctx, &runtime, "FOO")?.0;
    assert!(source.users_in_conflict(&mut ctx, name, symbol)?.is_empty());

    let second = package(&mut ctx, &runtime, "CONFLICT-TWO")?;
    second.intern(&mut ctx, &runtime, "FOO")?;
    second.export(&mut ctx, &runtime, name)?;
    user.use_package(&mut ctx, &runtime, second.as_word())?;
    assert_eq!(
        source.users_in_conflict(&mut ctx, name, symbol)?,
        [(
            user.as_word(),
            inherited.first().copied().ok_or(ObjectError::Layout)?
        )]
    );
    Ok(())
}

#[test]
fn exports_conflict_when_one_name_has_two_external_symbols() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O'])?;
    let first = package(&mut ctx, &runtime, "CONFLICT-ONE")?;
    let second = package(&mut ctx, &runtime, "CONFLICT-TWO")?;
    let same = package(&mut ctx, &runtime, "CONFLICT-SAME")?;
    let symbol = first.intern(&mut ctx, &runtime, "FOO")?.0;
    second.intern(&mut ctx, &runtime, "FOO")?;
    same.import(&mut ctx, &runtime, name, symbol)?;
    first.export(&mut ctx, &runtime, name)?;
    same.export(&mut ctx, &runtime, name)?;
    assert!(!first.exports_conflict(&mut ctx, second.as_word(), None)?);

    second.export(&mut ctx, &runtime, name)?;
    assert!(first.exports_conflict(&mut ctx, second.as_word(), None)?);
    assert!(!first.exports_conflict(&mut ctx, same.as_word(), None)?);

    let user = package(&mut ctx, &runtime, "CONFLICT-USER")?;
    assert!(first.exports_conflict(&mut ctx, second.as_word(), Some(user))?);
    user.intern(&mut ctx, &runtime, "FOO")?;
    assert!(first.exports_conflict(&mut ctx, second.as_word(), Some(user))?);
    user.shadow(&mut ctx, &runtime, name)?;
    assert!(!first.exports_conflict(&mut ctx, second.as_word(), Some(user))?);
    Ok(())
}

#[test]
fn the_replacement_after_unintern_is_not_the_removed_symbol() -> Result<(), ObjectError> {
    let (runtime, mut ctx) = start()?;
    let name = make_string(&mut ctx, &runtime, &['F', 'O', 'O'])?;
    package(&mut ctx, &runtime, "CONFLICT-USER")?.shadow(&mut ctx, &runtime, name)?;
    let (user, name, symbols) =
        user_of_exporters(&mut ctx, &runtime, &["CONFLICT-ONE", "CONFLICT-TWO"])?;
    for removed in &symbols {
        user.shadowing_import(&mut ctx, &runtime, *removed)?;
        let replacement = user.replacement_after_unintern(&mut ctx, name)?;
        assert!(replacement.is_some_and(|symbol| symbol != *removed && symbols.contains(&symbol)));
    }
    let absent = make_string(&mut ctx, &runtime, &['B', 'A', 'R'])?;
    assert_eq!(user.replacement_after_unintern(&mut ctx, absent)?, None);
    Ok(())
}
