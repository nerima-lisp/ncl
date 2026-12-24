use super::correctable_error::correctable_package_error;
use super::list_items;
use ncl_object::{
    HeapRootedWord, ObjectError, Package, PackageError, Runtime, ThreadContext, Word, make_string,
};
use ncl_packages::{PackageConflicts, PackageListOperations};

/// Make `package` use every one of `used`. When that makes different symbols of one name
/// accessible, ask first; `CONTINUE` keeps the symbol accessible first as a shadowing symbol.
pub fn use_packages(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    used: &[HeapRootedWord],
) -> Result<(), ObjectError> {
    let mut package = package;
    ncl_object::with_root(ctx, &mut package, |ctx, package| {
        let target = Package::from_word(*package);
        target.ensure_unlocked(ctx)?;
        let mut in_conflict = conflicting_export(ctx, used, Some(target))?.is_some();
        for used in used {
            in_conflict |= !target.symbols_in_conflict(ctx, used.get())?.is_empty();
        }
        if in_conflict {
            correctable_package_error(ctx, runtime, PackageError::Conflict, *package)?;
        }
        use_packages_keeping_symbols(ctx, runtime, *package, used)
    })
}

/// Make `package` use every one of `used`, keeping each accessible symbol in conflict as a
/// shadowing symbol.
pub fn use_packages_keeping_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    used: &[HeapRootedWord],
) -> Result<(), ObjectError> {
    let mut package = package;
    ncl_object::with_root(ctx, &mut package, |ctx, package| {
        for used in used {
            let kept = Package::from_word(*package).symbols_in_conflict(ctx, used.get())?;
            ncl_object::with_roots(ctx, &kept, |ctx, kept| {
                kept.iter().try_for_each(|symbol| {
                    Package::from_word(*package).shadowing_import(ctx, runtime, **symbol)
                })
            })?;
            Package::from_word(*package).use_package(ctx, runtime, used.get())?;
        }
        Ok(())
    })
}

/// Ask before one new package uses all of `used`, when two of them export different symbols of
/// one name.
pub fn confirm_use_list(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    used: &[HeapRootedWord],
) -> Result<(), ObjectError> {
    conflicting_export(ctx, used, None)?.map_or(Ok(()), |package| {
        correctable_package_error(ctx, runtime, PackageError::Conflict, package)
    })
}

/// The first of `used`, none of them locked, that exports a different symbol than an earlier one
/// under a name that `target` does not shadow. Packages that `target` uses already do not count.
fn conflicting_export(
    ctx: &mut ThreadContext,
    used: &[HeapRootedWord],
    target: Option<Package>,
) -> Result<Option<Word>, ObjectError> {
    for package in used {
        Package::from_word(package.get()).ensure_unlocked(ctx)?;
    }
    let in_use = match target {
        Some(target) => list_items(ctx, target.use_list(ctx)?)?,
        None => Vec::new(),
    };
    let added = used
        .iter()
        .map(HeapRootedWord::get)
        .filter(|package| !in_use.contains(package))
        .collect::<Vec<_>>();
    for (index, later) in added.iter().copied().enumerate() {
        for earlier in added.iter().copied().take(index) {
            if Package::from_word(earlier).exports_conflict(ctx, later, target)? {
                return Ok(Some(later));
            }
        }
    }
    Ok(None)
}

/// Remove the symbol called `name` from `package`. When that would reveal different inherited
/// symbols, ask first; `CONTINUE` puts one of them in its place as a shadowing symbol.
pub fn unintern(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    package: Word,
    name: &str,
) -> Result<bool, ObjectError> {
    let mut package = package;
    ncl_object::with_root(ctx, &mut package, |ctx, package| {
        Package::from_word(*package).ensure_unlocked(ctx)?;
        let mut name = make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
        ncl_object::with_root(ctx, &mut name, |ctx, name| {
            let revealed = Package::from_word(*package).replacement_after_unintern(ctx, *name)?;
            if revealed.is_none() {
                return Package::from_word(*package).unintern(ctx, runtime, *name);
            }
            correctable_package_error(ctx, runtime, PackageError::Conflict, *package)?;
            let target = Package::from_word(*package);
            match target.replacement_after_unintern(ctx, *name)? {
                Some(symbol) => target.shadowing_import(ctx, runtime, symbol).map(|()| true),
                None => target.unintern(ctx, runtime, *name),
            }
        })
    })
}
