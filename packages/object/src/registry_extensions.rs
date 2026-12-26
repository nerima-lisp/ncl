use crate::hash_table::{HashTable, string_equal};
use crate::widetag;
use crate::{ObjectError, Package, Runtime, ThreadContext, make_string, with_root};
use ncl_sys::{HeapConfig, Word};

fn standard_package_name(name: &str) -> (&str, Option<&'static str>) {
    if name == "CL" || name == "COMMON-LISP" {
        ("COMMON-LISP", Some("CL"))
    } else if name == "CL-USER" || name == "COMMON-LISP-USER" {
        ("COMMON-LISP-USER", Some("CL-USER"))
    } else {
        (name, None)
    }
}

impl Runtime {
    /// Return all packages currently registered in the runtime.
    ///
    /// # Errors
    /// Returns an object error when the package registry is malformed.
    pub fn all_packages(&self, ctx: &ThreadContext) -> Result<Vec<Word>, ObjectError> {
        let table = Self::table(&self.packages)?;
        let mut packages = Vec::new();
        HashTable::from_word(table).for_each_entry(ctx, |_, package| packages.push(package))?;
        Ok(packages)
    }

    /// Create a package if it does not already exist.
    ///
    /// # Errors
    /// Returns an allocation or layout error.
    pub fn ensure_package(&self, ctx: &mut ThreadContext, name: &str) -> Result<Word, ObjectError> {
        let (canonical_name, nickname) = standard_package_name(name);
        if canonical_name != name
            && let Some(package) = self.resolve_package(ctx, name, false)?
        {
            return Ok(package);
        }
        let existing = if nickname.is_some() {
            self.resolve_package(ctx, canonical_name, true)?
        } else {
            self.resolve_package(ctx, canonical_name, false)?
        };
        if let Some(mut package) = existing {
            if let Some(nickname) = nickname
                && self.resolve_package(ctx, nickname, false)?.is_none()
            {
                self.register_standard_nickname(ctx, &mut package, nickname)?;
            }
            return Ok(package);
        }
        if let Some(nickname) = nickname {
            let mut nickname_word = make_string(ctx, self, &nickname.chars().collect::<Vec<_>>())?;
            with_root(ctx, &mut nickname_word, |ctx, nickname_word| {
                self.check_package_name(ctx, Word::NIL, *nickname_word)
            })?;
        }
        let mut name_word = make_string(ctx, self, &canonical_name.chars().collect::<Vec<_>>())?;
        with_root(ctx, &mut name_word, |context, name_word| {
            let existing = if nickname.is_some() {
                self.resolve_package(context, canonical_name, true)?
            } else {
                self.resolve_package(context, canonical_name, false)?
            };
            if let Some(mut package) = existing {
                if let Some(nickname) = nickname
                    && self.resolve_package(context, nickname, false)?.is_none()
                {
                    self.register_standard_nickname(context, &mut package, nickname)?;
                }
                return Ok(package);
            }
            let mut package = Package::new(context, self, canonical_name)?.as_word();
            with_root(context, &mut package, |context, package| {
                self.register_package_name(context, *package, *name_word)
            })?;
            if let Some(nickname) = nickname {
                self.register_standard_nickname(context, &mut package, nickname)?;
            }
            if canonical_name == "COMMON-LISP" {
                with_root(context, &mut package, |context, package| {
                    for name in crate::common_lisp_symbols::COMMON_LISP_SYMBOLS {
                        if matches!(*name, "NIL" | "T") {
                            continue;
                        }
                        Package::from_word(*package)
                            .intern_with_visibility(context, self, name, true)?;
                    }
                    Ok::<(), ObjectError>(())
                })?;
            }
            Ok(package)
        })
    }

    fn register_standard_nickname(
        &self,
        ctx: &mut ThreadContext,
        package: &mut Word,
        nickname: &str,
    ) -> Result<(), ObjectError> {
        with_root(ctx, package, |ctx, package| {
            let mut nickname = make_string(ctx, self, &nickname.chars().collect::<Vec<_>>())?;
            with_root(ctx, &mut nickname, |ctx, nickname| {
                self.check_package_name(ctx, *package, *nickname)?;
                Package::from_word(*package).register_nickname(ctx, self, *nickname)?;
                self.register_package_name(ctx, *package, *nickname)
            })
        })
    }

    /// Check whether a name is available in the runtime's package registry.
    ///
    /// # Errors
    /// Returns [`ObjectError::PackageConflict`] when another package owns the name.
    pub fn check_package_name(
        &self,
        ctx: &mut ThreadContext,
        package: Word,
        name: Word,
    ) -> Result<(), ObjectError> {
        if let Some(found) = HashTable::from_word(Self::table(&self.packages)?).get(ctx, name)?
            && found != package
        {
            return Err(ObjectError::PackageConflict);
        }
        Ok(())
    }

    /// Insert a package name in the runtime's rooted package table.
    ///
    /// The table key is the authoritative name registry. A key that is registered
    /// here but absent from the package's `NAME` or `NICKNAMES` metadata is not
    /// removed by `delete_package` or `rename_package`; for packages that keep
    /// metadata, callers must update the key and the metadata together.
    ///
    /// # Errors
    /// Returns [`ObjectError::TypeError`] when the name is not a string, or an object error if
    /// the name conflicts or the table is malformed.
    pub fn register_package_name(
        &self,
        ctx: &mut ThreadContext,
        package: Word,
        name: Word,
    ) -> Result<(), ObjectError> {
        if ncl_sys::object_widetag(&ctx.thread, name) != Some(widetag::STRING) {
            return Err(ObjectError::TypeError);
        }
        let mut package = package;
        with_root(ctx, &mut package, |ctx, package| {
            let mut name = name;
            with_root(ctx, &mut name, |ctx, name| {
                self.check_package_name(ctx, *package, *name)?;
                HashTable::from_word(Self::table(&self.packages)?)
                    .insert(ctx, self, *name, *package)
            })
        })
    }

    /// Remove one name from the runtime's rooted package table.
    ///
    /// The table key is authoritative. Removing a key leaves the package's
    /// `NAME` and `NICKNAMES` metadata unchanged, so callers that keep metadata
    /// must remove the name there as well. `delete_package` and `rename_package`
    /// do not remove keys that are absent from the metadata; this function does.
    ///
    /// # Errors
    /// Returns an object error if the table is malformed.
    pub fn unregister_package_name(
        &self,
        ctx: &mut ThreadContext,
        name: Word,
    ) -> Result<bool, ObjectError> {
        Ok(HashTable::from_word(Self::table(&self.packages)?)
            .remove(ctx, self, name)?
            .is_some())
    }

    /// Remove a registered package name only when `package` owns it.
    ///
    /// # Errors
    /// Returns an object error when the registry is malformed.
    pub fn unregister_package_name_for_package(
        &self,
        ctx: &mut ThreadContext,
        package: Word,
        name: Word,
    ) -> Result<bool, ObjectError> {
        let mut package = package;
        with_root(ctx, &mut package, |ctx, package| {
            let mut name = name;
            with_root(ctx, &mut name, |ctx, name| {
                let table = HashTable::from_word(Self::table(&self.packages)?);
                if table.get(ctx, *name)? != Some(*package) {
                    return Ok(false);
                }
                self.unregister_package_name(ctx, *name)
            })
        })
    }

    /// Return whether `package` is registered under its primary name.
    ///
    /// # Errors
    /// Returns an object error when package metadata or the registry is malformed.
    pub fn package_is_registered(
        &self,
        ctx: &mut ThreadContext,
        package: Word,
    ) -> Result<bool, ObjectError> {
        let mut package = package;
        with_root(ctx, &mut package, |ctx, package| {
            let mut name = Package::from_word(*package).name(ctx)?;
            with_root(ctx, &mut name, |ctx, name| {
                let table = HashTable::from_word(Self::table(&self.packages)?);
                Ok(table.get(ctx, *name)? == Some(*package))
            })
        })
    }

    fn resolve_package(
        &self,
        ctx: &ThreadContext,
        name: &str,
        primary_only: bool,
    ) -> Result<Option<Word>, ObjectError> {
        let table = HashTable::from_word(Self::table(&self.packages)?);
        let Some(package) = table.get_string(ctx, name)? else {
            return Ok(None);
        };
        if primary_only && !string_equal(ctx, Package::from_word(package).name(ctx)?, name) {
            return Ok(None);
        }
        Ok(Some(package))
    }

    #[must_use]
    pub fn find_package(&self, context: &ThreadContext, name: &str) -> Option<Word> {
        self.resolve_package(context, name, false).ok().flatten()
    }

    #[must_use]
    pub fn gc_config(&self) -> HeapConfig {
        HeapConfig {
            dynamic_space_size: self.heap.dynamic_space_size(),
            bytes_considered_between_gcs: self.heap.bytes_considered_between_gcs(),
        }
    }

    /// Register a class object by name.
    ///
    /// # Errors
    /// Returns an allocation, layout, or storage error.
    pub fn define_class(
        &self,
        ctx: &mut ThreadContext,
        name: impl Into<String>,
        class: Word,
    ) -> Result<(), ObjectError> {
        let name = name.into();
        let mut class = class;
        with_root(ctx, &mut class, |context, class| {
            let mut name = make_string(context, self, &name.chars().collect::<Vec<_>>())?;
            with_root(context, &mut name, |context, name| {
                let mut table = Self::table(&self.classes)?;
                with_root(context, &mut table, |context, table| {
                    HashTable::from_word(*table).insert(context, self, *name, *class)
                })
            })
        })
    }

    /// Look up a registered class object.
    ///
    /// The lookup does not allocate, so the caller's `Word`s stay valid.
    #[must_use]
    pub fn class(&self, ctx: &mut ThreadContext, name: &str) -> Option<Word> {
        let table = Self::table(&self.classes).ok()?;
        HashTable::from_word(table)
            .get_string(ctx, name)
            .ok()
            .flatten()
    }

    pub fn add_feature(&self, feature: impl Into<String>) {
        let mut features = self
            .features
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let feature = feature.into();
        if !features.contains(&feature) {
            features.push(feature);
        }
    }

    #[must_use]
    pub fn features(&self) -> Vec<String> {
        self.features
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}
