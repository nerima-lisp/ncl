//! Common Lisp package model operations.

mod conflicts;
mod lists;
mod package_operations;
mod runtime_operations;

use ncl_object::{ObjectError, Package, Runtime, StringObject, ThreadContext, Word};

/// CLHS operations over a package's internal and external symbol membership.
pub trait PackageListOperations {
    /// Add a package to this package's use list.
    ///
    /// The caller resolves the name conflicts that [`PackageConflicts::symbols_in_conflict`]
    /// reports first; this only records the relation.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if either package or its use-list data is invalid.
    fn use_package(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        package: Word,
    ) -> Result<bool, ObjectError>;

    /// Remove a package from this package's use list.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if either package or its use-list data is invalid.
    fn unuse_package(self, ctx: &mut ThreadContext, package: Word) -> Result<bool, ObjectError>;

    /// Remove a symbol with the given name from this package.
    ///
    /// # Errors
    /// Returns [`ObjectError::PackageConflict`] if the symbol shadows two different inherited
    /// symbols, and another [`ObjectError`] if the package is locked or its symbol data is invalid.
    fn unintern(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
    ) -> Result<bool, ObjectError>;

    /// Ensure this package has a present symbol with the given name and marks it shadowing.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package is locked or its symbol data is invalid.
    fn shadow(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
    ) -> Result<(), ObjectError>;

    /// Import a symbol and mark it as shadowing in this package.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package is locked or the symbol data is invalid.
    fn shadowing_import(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        symbol: Word,
    ) -> Result<(), ObjectError>;
}

/// CLHS operations over package symbols, exports, and local nicknames.
pub trait PackageOperations {
    /// Visit each distinct internal and external symbol in the package.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if symbol-list traversal fails or detects a cycle.
    fn for_each_symbol<F>(self, ctx: &ThreadContext, visit: F) -> Result<(), ObjectError>
    where
        F: FnMut(Word);

    /// Add a nickname to this package.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package or its nickname data is invalid.
    fn add_nickname(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        nickname: Word,
    ) -> Result<bool, ObjectError>;

    /// Export a present or inherited symbol from this package.
    ///
    /// # Errors
    /// Returns [`ObjectError::PackageConflict`] if [`PackageConflicts::users_in_conflict`] names a
    /// package, and another [`ObjectError`] if the package is locked or its symbol data is invalid.
    fn export(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
    ) -> Result<bool, ObjectError>;

    /// Export a symbol that is absent or inherited under its name.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package is locked, names conflict, or insertion fails.
    fn export_absent_symbol(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        symbol: Word,
    ) -> Result<(), ObjectError>;

    /// Make an external symbol internal in this package.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package is locked or its symbol data is invalid.
    fn unexport(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
    ) -> Result<bool, ObjectError>;

    /// Import a symbol under the given name into this package.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the package is locked, symbol data is invalid, or names conflict.
    fn import(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
        symbol: Word,
    ) -> Result<(), ObjectError>;

    /// Resolve a package-local nickname.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if the nickname list or one of its objects is invalid.
    fn resolve_local_nickname(
        self,
        ctx: &ThreadContext,
        nickname: StringObject,
    ) -> Result<Option<Package>, ObjectError>;
}

/// Name conflicts that an operation would cause, found without changing or allocating anything.
///
/// The words returned are not rooted.
pub trait PackageConflicts: Sized {
    /// The packages using this one that see a symbol called `name` other than `symbol` and do
    /// not shadow it, so that exporting `symbol` conflicts there, each with the symbol that it
    /// finds now. None when this package exports `symbol` already. A symbol that a package
    /// inherits only from this one does not count, as `symbol` takes its place.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if package data is invalid.
    fn users_in_conflict(
        self,
        ctx: &mut ThreadContext,
        name: Word,
        symbol: Word,
    ) -> Result<Vec<(Word, Word)>, ObjectError>;

    /// The symbols accessible in this package, and not shadowing, that share a name with a
    /// different external symbol of `used`. None when this package uses `used` already.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if package data is invalid.
    fn symbols_in_conflict(
        self,
        ctx: &mut ThreadContext,
        used: Word,
    ) -> Result<Vec<Word>, ObjectError>;

    /// Whether this package and `other` export different symbols of a name that `user`, if any,
    /// does not shadow.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if package data is invalid.
    fn exports_conflict(
        self,
        ctx: &mut ThreadContext,
        other: Word,
        user: Option<Self>,
    ) -> Result<bool, ObjectError>;

    /// The inherited symbol to put in place of the shadowing symbol called `name` when removing
    /// that symbol would reveal several different ones, or `None` when it would not.
    ///
    /// The first package on the use list that exports a symbol other than the removed one
    /// decides.
    ///
    /// # Errors
    /// Returns [`ObjectError`] if package data is invalid.
    fn replacement_after_unintern(
        self,
        ctx: &mut ThreadContext,
        name: Word,
    ) -> Result<Option<Word>, ObjectError>;
}

pub use runtime_operations::RuntimePackageOperations;
