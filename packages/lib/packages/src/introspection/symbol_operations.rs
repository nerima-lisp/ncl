use super::correctable_error::correctable_package_error;
use ncl_object::{ObjectError, Package, PackageError, Runtime, ThreadContext, Word, symbol_name};
use ncl_packages::{PackageConflicts, PackageListOperations, PackageOperations};

/// Whether `symbol` itself, not another symbol of its name, is accessible in `package`.
pub fn is_accessible(
    ctx: &mut ThreadContext,
    package: Word,
    symbol: Word,
) -> Result<bool, ObjectError> {
    let name = symbol_name(ctx, symbol)?;
    let found = Package::from_word(package).find_symbol(ctx, name)?;
    Ok(found.is_some_and(|(found, _)| found == symbol))
}

/// Import `symbol`, or shadow the different symbol of its name when `CONTINUE` is chosen.
pub fn import_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    symbol: Word,
) -> Result<(), ObjectError> {
    let (mut package, mut symbol) = (package, symbol);
    ncl_object::with_root(ctx, &mut package, |ctx, package| {
        ncl_object::with_root(ctx, &mut symbol, |ctx, symbol| {
            let name = symbol_name(ctx, *symbol)?;
            match Package::from_word(*package).import(ctx, runtime, name, *symbol) {
                Err(ObjectError::PackageConflict) => {
                    correctable_package_error(ctx, runtime, PackageError::Conflict, *package)?;
                    Package::from_word(*package).shadowing_import(ctx, runtime, *symbol)
                }
                imported => imported,
            }
        })
    })
}

/// Export `symbol`. Ask first when it is not accessible, and `CONTINUE` imports it; ask when a
/// package using `package` sees a different symbol of its name, and `CONTINUE` keeps that symbol
/// there as a shadowing symbol.
pub fn export_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    symbol: Word,
) -> Result<(), ObjectError> {
    let (mut package, mut symbol) = (package, symbol);
    ncl_object::with_root(ctx, &mut package, |ctx, package| {
        ncl_object::with_root(ctx, &mut symbol, |ctx, symbol| {
            let in_conflict = !unlocked_users_in_conflict(ctx, *package, *symbol)?.is_empty();
            if !is_accessible(ctx, *package, *symbol)? {
                correctable_package_error(ctx, runtime, PackageError::Conflict, *package)?;
            }
            if in_conflict {
                correctable_package_error(ctx, runtime, PackageError::Conflict, *package)?;
            }
            unlocked_users_in_conflict(ctx, *package, *symbol)?;
            let name = symbol_name(ctx, *symbol)?;
            let found = Package::from_word(*package).find_symbol(ctx, name)?;
            let direct = found.is_none_or(|(found, status)| {
                found == *symbol && status == ncl_object::FindStatus::Inherited
            });
            if !direct {
                import_symbol(ctx, runtime, *package, *symbol)?;
            }
            while let Some((user, kept)) = unlocked_users_in_conflict(ctx, *package, *symbol)?.pop()
            {
                Package::from_word(user).shadowing_import(ctx, runtime, kept)?;
            }
            let name = symbol_name(ctx, *symbol)?;
            if direct {
                Package::from_word(*package).export_absent_symbol(ctx, runtime, *symbol)?;
            } else {
                Package::from_word(*package).export(ctx, runtime, name)?;
            }
            Ok(())
        })
    })
}

/// The packages where exporting `symbol` from `package` conflicts, each with the symbol it sees,
/// when neither `package` nor any of them is locked.
fn unlocked_users_in_conflict(
    ctx: &mut ThreadContext,
    package: Word,
    symbol: Word,
) -> Result<Vec<(Word, Word)>, ObjectError> {
    let package = Package::from_word(package);
    package.ensure_unlocked(ctx)?;
    let name = symbol_name(ctx, symbol)?;
    let users = package.users_in_conflict(ctx, name, symbol)?;
    for (user, _) in &users {
        Package::from_word(*user).ensure_unlocked(ctx)?;
    }
    Ok(users)
}

pub fn unexport_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    symbol: Word,
) -> Result<(), ObjectError> {
    if !is_accessible(ctx, package, symbol)? {
        return Err(ObjectError::PackageConflict);
    }
    let name = symbol_name(ctx, symbol)?;
    Package::from_word(package).unexport(ctx, runtime, name)?;
    Ok(())
}
