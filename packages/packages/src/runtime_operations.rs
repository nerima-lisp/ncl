use crate::lists::detach;
use ncl_object::package::{NAME, NICKNAMES};
use ncl_object::{ObjectError, Package, Runtime, ThreadContext, Word, car, cdr, put};

/// CLHS operations that update the runtime's package registry.
pub trait RuntimePackageOperations {
    /// Rename a registered package and replace its nickname list.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package, name, nicknames, or registry is invalid.
    fn rename_package(
        &self,
        ctx: &mut ThreadContext,
        package: Package,
        name: Word,
        nicknames: Word,
    ) -> Result<(), ObjectError>;

    /// Remove a package from the runtime registry and from the lists of the packages it uses
    /// and of those that use it. A name that another package has taken since stays registered.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package or one that uses it is locked, or if package
    /// metadata or registry state is malformed.
    fn delete_package(
        &self,
        ctx: &mut ThreadContext,
        package: Package,
    ) -> Result<bool, ObjectError>;
}

impl RuntimePackageOperations for Runtime {
    fn rename_package(
        &self,
        ctx: &mut ThreadContext,
        package: Package,
        name: Word,
        nicknames: Word,
    ) -> Result<(), ObjectError> {
        let mut package_word = package.as_word();
        ncl_object::with_root(ctx, &mut package_word, |ctx, package| {
            Package::from_word(*package).ensure_unlocked(ctx)?;
            let mut name = name;
            ncl_object::with_root(ctx, &mut name, |ctx, name| {
                ncl_object::string_length(ctx, *name)?;
                let mut nicknames = nicknames;
                ncl_object::with_root(ctx, &mut nicknames, |ctx, nicknames| {
                    let mut names = *nicknames;
                    while names != Word::NIL {
                        let nickname = car(ctx, names).map_err(|_| ObjectError::Layout)?;
                        ncl_object::string_length(ctx, nickname)?;
                        self.check_package_name(ctx, *package, nickname)?;
                        names = cdr(ctx, names).map_err(|_| ObjectError::Layout)?;
                    }
                    self.check_package_name(ctx, *package, *name)?;

                    let old_name = Package::from_word(*package).name(ctx)?;
                    self.unregister_package_name_for_package(ctx, *package, old_name)?;
                    let mut old_nicknames = Package::from_word(*package).nicknames(ctx)?;
                    while old_nicknames != Word::NIL {
                        let nickname = car(ctx, old_nicknames).map_err(|_| ObjectError::Layout)?;
                        self.unregister_package_name_for_package(ctx, *package, nickname)?;
                        old_nicknames = cdr(ctx, old_nicknames).map_err(|_| ObjectError::Layout)?;
                    }
                    put(ctx, *package, NAME, *name)?;
                    put(ctx, *package, NICKNAMES, *nicknames)?;
                    self.register_package_name(ctx, *package, *name)?;
                    let mut names = *nicknames;
                    while names != Word::NIL {
                        let nickname = car(ctx, names).map_err(|_| ObjectError::Layout)?;
                        self.register_package_name(ctx, *package, nickname)?;
                        names = cdr(ctx, names).map_err(|_| ObjectError::Layout)?;
                    }
                    Ok(())
                })
            })
        })
    }

    fn delete_package(
        &self,
        ctx: &mut ThreadContext,
        package: Package,
    ) -> Result<bool, ObjectError> {
        let mut package_word = package.as_word();
        ncl_object::with_root(ctx, &mut package_word, |ctx, package| {
            Package::from_word(*package).ensure_unlocked(ctx)?;
            detach(ctx, *package)?;
            let mut name = Package::from_word(*package).name(ctx)?;
            ncl_object::with_root(ctx, &mut name, |ctx, name| {
                let mut nicknames = Package::from_word(*package).nicknames(ctx)?;
                let mut removed = self.unregister_package_name_for_package(ctx, *package, *name)?;
                while nicknames != Word::NIL {
                    let mut nickname = car(ctx, nicknames).map_err(|_| ObjectError::Layout)?;
                    ncl_object::with_root(ctx, &mut nickname, |ctx, nickname| {
                        removed |=
                            self.unregister_package_name_for_package(ctx, *package, *nickname)?;
                        Ok(())
                    })?;
                    nicknames = cdr(ctx, nicknames).map_err(|_| ObjectError::Layout)?;
                }
                if removed {
                    put(ctx, *package, NAME, Word::NIL)?;
                }
                Ok(removed)
            })
        })
    }
}
