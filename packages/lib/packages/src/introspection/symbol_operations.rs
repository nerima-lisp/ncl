use super::correctable_error::correctable_package_error;
use ncl_object::{ObjectError, Package, PackageError, Runtime, ThreadContext, Word, symbol_name};
use ncl_packages::{PackageListOperations, PackageOperations};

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

/// Export `symbol`, importing it first when it is not accessible and `CONTINUE` is chosen.
pub fn export_symbol(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    symbol: Word,
) -> Result<(), ObjectError> {
    let (mut package, mut symbol) = (package, symbol);
    ncl_object::with_root(ctx, &mut package, |ctx, package| {
        ncl_object::with_root(ctx, &mut symbol, |ctx, symbol| {
            if !is_accessible(ctx, *package, *symbol)? {
                correctable_package_error(ctx, runtime, PackageError::Conflict, *package)?;
                import_symbol(ctx, runtime, *package, *symbol)?;
            }
            let name = symbol_name(ctx, *symbol)?;
            Package::from_word(*package).export(ctx, runtime, name)?;
            Ok(())
        })
    })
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
