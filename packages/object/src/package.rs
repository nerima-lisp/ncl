//! Heap-resident package namespaces.
use crate::hash_table::{HashTable, HashTest, Weakness};
use crate::object_access::{get, put};
use crate::widetag;
use crate::{ObjectError, Runtime, ThreadContext, make_cons, make_string, make_symbol};
use ncl_sys::Word;
mod metadata;
crate::word_newtype!(Package);
/// Result of looking up a name in a package.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FindStatus {
    Internal,
    External,
    Inherited,
}
pub const LOCK: usize = 0;
pub const GENSYM: usize = 1;
pub const NAME: usize = 2;
pub const NICKNAMES: usize = 3;
pub const USE_LIST: usize = 4;
pub const USED_BY: usize = 5;
pub const INTERNAL: usize = 6;
pub const EXTERNAL: usize = 7;
pub const SHADOWING: usize = 8;
pub const LOCAL_NICKNAMES: usize = 9;
pub const DOCUMENTATION: usize = 10;
pub(crate) fn reference_words() -> Vec<usize> {
    vec![
        NAME,
        NICKNAMES,
        USE_LIST,
        USED_BY,
        INTERNAL,
        EXTERNAL,
        SHADOWING,
        LOCAL_NICKNAMES,
        DOCUMENTATION,
    ]
}

impl Package {
    /// Allocate an empty package and its internal and external symbol tables.
    ///
    /// # Errors
    /// Returns an allocation or layout error when package objects cannot be built.
    ///
    /// # Panics
    /// Panics if a root token cannot be removed in stack order.
    pub fn new(
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &str,
    ) -> Result<Self, ObjectError> {
        let mut name_word = make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
        crate::with_root(ctx, &mut name_word, |ctx, name_word| {
            let mut internal =
                HashTable::new(ctx, runtime, HashTest::Equal, Weakness::None)?.as_word();
            crate::with_root(ctx, &mut internal, |ctx, internal| {
                let mut external =
                    HashTable::new(ctx, runtime, HashTest::Equal, Weakness::None)?.as_word();
                crate::with_root(ctx, &mut external, |ctx, external| {
                    let object = crate::allocate(ctx, runtime, widetag::PACKAGE, 11)?;
                    for (slot, value) in [
                        (LOCK, Word::fixnum(0)),
                        (GENSYM, Word::fixnum(0)),
                        (NAME, *name_word),
                        (NICKNAMES, Word::NIL),
                        (USE_LIST, Word::NIL),
                        (USED_BY, Word::NIL),
                        (INTERNAL, *internal),
                        (EXTERNAL, *external),
                        (SHADOWING, Word::NIL),
                        (LOCAL_NICKNAMES, Word::NIL),
                        (DOCUMENTATION, Word::NIL),
                    ] {
                        put(ctx, object, slot, value)?;
                    }
                    Ok(Self::from_word(object))
                })
            })
        })
    }
    /// Return the package name object.
    ///
    /// # Errors
    /// Returns a layout error when the package object is malformed.
    pub fn name(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        get(ctx, self.0, widetag::PACKAGE, NAME)
    }

    /// Return this package's registered nicknames.
    ///
    /// # Errors
    /// Returns a layout error when the package object is malformed.
    pub fn nicknames(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        get(ctx, self.0, widetag::PACKAGE, NICKNAMES)
    }

    /// Return this package's shadowing symbol list.
    ///
    /// # Errors
    /// Returns a layout error when the package object is malformed.
    pub fn shadowing_symbols(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        get(ctx, self.0, widetag::PACKAGE, SHADOWING)
    }

    /// Return the packages used by this package.
    ///
    /// # Errors
    /// Returns an object error when package metadata is malformed.
    pub fn use_list(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        get(ctx, self.0, widetag::PACKAGE, USE_LIST)
    }

    /// Return the packages that use this package.
    ///
    /// # Errors
    /// Returns an object error when package metadata is malformed.
    pub fn used_by_list(self, ctx: &ThreadContext) -> Result<Word, ObjectError> {
        get(ctx, self.0, widetag::PACKAGE, USED_BY)
    }

    /// Add a nickname to this package.
    ///
    /// # Errors
    /// Returns an allocation or layout error when the nickname list is malformed.
    ///
    /// # Panics
    /// Panics if a root token cannot be removed in stack order.
    pub(crate) fn register_nickname(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        nickname: Word,
    ) -> Result<bool, ObjectError> {
        let mut package = self.0;
        crate::with_root(ctx, &mut package, |ctx, package| {
            Self::from_word(*package).ensure_unlocked(ctx)?;
            let mut nickname = nickname;
            crate::with_root(ctx, &mut nickname, |ctx, nickname| {
                let mut names = get(ctx, *package, widetag::PACKAGE, NICKNAMES)?;
                while names != Word::NIL {
                    if ncl_sys::read_cons_word(&ctx.thread, names, 0) == Some(*nickname) {
                        return Ok(false);
                    }
                    names = ncl_sys::read_cons_word(&ctx.thread, names, 1)
                        .ok_or(ObjectError::Layout)?;
                }
                let names = make_cons(
                    ctx,
                    runtime,
                    *nickname,
                    get(ctx, *package, widetag::PACKAGE, NICKNAMES)?,
                )?;
                put(ctx, *package, NICKNAMES, names)?;
                Ok(true)
            })
        })
    }
    /// Find an accessible symbol in this package.
    ///
    /// # Errors
    /// Returns a layout error when an accessible symbol or package list is malformed.
    pub fn find_symbol(
        self,
        ctx: &mut ThreadContext,
        name: Word,
    ) -> Result<Option<(Word, FindStatus)>, ObjectError> {
        self.find_symbol_with(ctx, |ctx, table| table.get(ctx, name))
    }
    /// Find an accessible symbol by name without allocating.
    ///
    /// Prefer this over [`Self::find_symbol`] when the name is not already a
    /// Lisp string: allocating one can move the caller's objects.
    ///
    /// # Errors
    /// Returns a layout error when an accessible symbol or package list is malformed.
    pub fn find_symbol_by_name(
        self,
        ctx: &mut ThreadContext,
        name: &str,
    ) -> Result<Option<(Word, FindStatus)>, ObjectError> {
        self.find_symbol_with(ctx, |ctx, table| table.get_string(ctx, name))
    }
    fn find_symbol_with(
        self,
        ctx: &mut ThreadContext,
        mut lookup: impl FnMut(&mut ThreadContext, HashTable) -> Result<Option<Word>, ObjectError>,
    ) -> Result<Option<(Word, FindStatus)>, ObjectError> {
        let internal = HashTable::from_word(get(ctx, self.0, widetag::PACKAGE, INTERNAL)?);
        if let Some(symbol) = lookup(ctx, internal)? {
            return Ok(Some((symbol, FindStatus::Internal)));
        }
        let external = HashTable::from_word(get(ctx, self.0, widetag::PACKAGE, EXTERNAL)?);
        if let Some(symbol) = lookup(ctx, external)? {
            return Ok(Some((symbol, FindStatus::External)));
        }
        let mut used = get(ctx, self.0, widetag::PACKAGE, USE_LIST)?;
        while used != Word::NIL {
            let package =
                ncl_sys::read_cons_word(&ctx.thread, used, 0).ok_or(ObjectError::Layout)?;
            let external = HashTable::from_word(get(ctx, package, widetag::PACKAGE, EXTERNAL)?);
            if let Some(symbol) = lookup(ctx, external)? {
                return Ok(Some((symbol, FindStatus::Inherited)));
            }
            used = ncl_sys::read_cons_word(&ctx.thread, used, 1).ok_or(ObjectError::Layout)?;
        }
        Ok(None)
    }
    /// Export an existing symbol word under `name` while bootstrapping.
    pub(crate) fn insert_external(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: Word,
        symbol: Word,
    ) -> Result<(), ObjectError> {
        get(ctx, self.0, widetag::PACKAGE, EXTERNAL)
            .and_then(|table| HashTable::from_word(table).insert(ctx, runtime, name, symbol))
    }
    /// Intern a symbol by name, returning its symbol and status.
    ///
    /// A symbol newly interned in KEYWORD is external, constant, and its own value.
    ///
    /// # Errors
    /// Returns an allocation or layout error when the symbol tables are malformed.
    ///
    /// # Panics
    /// Panics if a root token cannot be removed in stack order.
    pub fn intern(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &str,
    ) -> Result<(Word, FindStatus), ObjectError> {
        self.intern_with_visibility(ctx, runtime, name, false)
    }

    pub(crate) fn intern_with_visibility(
        self,
        ctx: &mut ThreadContext,
        runtime: &Runtime,
        name: &str,
        export: bool,
    ) -> Result<(Word, FindStatus), ObjectError> {
        let mut package = self.0;
        crate::with_root(ctx, &mut package, |ctx, package| {
            Self::from_word(*package).ensure_unlocked(ctx)?;
            if let Some(found) = Self::from_word(*package).find_symbol_by_name(ctx, name)? {
                return Ok(found);
            }
            let mut name_word = make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
            crate::with_root(ctx, &mut name_word, |ctx, name_word| {
                let mut symbol = make_symbol(ctx, runtime, *name_word)?;
                crate::with_root(ctx, &mut symbol, |ctx, symbol| {
                    put(
                        ctx,
                        *symbol,
                        crate::layout::symbol_offset::PACKAGE,
                        *package,
                    )?;
                    let keyword = runtime.find_package(ctx, "KEYWORD") == Some(*package);
                    let external = keyword || export;
                    let table_slot = if external { EXTERNAL } else { INTERNAL };
                    let status = if table_slot == EXTERNAL {
                        FindStatus::External
                    } else {
                        FindStatus::Internal
                    };
                    HashTable::from_word(get(ctx, *package, widetag::PACKAGE, table_slot)?)
                        .insert(ctx, runtime, *name_word, *symbol)?;
                    let keyword_bound = if keyword {
                        crate::set_symbol_value(ctx, *symbol, *symbol)
                            .and_then(|()| crate::set_symbol_constant(ctx, *symbol, true))
                    } else {
                        Ok(())
                    };
                    keyword_bound.map(|()| (*symbol, status))
                })
            })
        })
    }
    /// Generate an uninterned symbol.
    ///
    /// # Errors
    /// Returns an allocation or layout error when the gensym counter or symbol cannot be built.
    ///
    /// # Panics
    /// Panics if a root token cannot be removed in stack order.
    pub fn gensym(self, ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
        let mut package = self.0;
        crate::with_root(ctx, &mut package, |ctx, package| {
            let number = get(ctx, *package, widetag::PACKAGE, GENSYM)?
                .as_fixnum()
                .ok_or(ObjectError::Layout)?;
            put(ctx, *package, GENSYM, Word::fixnum(number + 1))?;
            let name = format!("G{number}");
            let name = make_string(ctx, runtime, &name.chars().collect::<Vec<_>>())?;
            make_symbol(ctx, runtime, name)
        })
    }
}

/// Canonical static NIL value.
#[must_use]
pub const fn nil() -> Word {
    Word::NIL
}

/// Canonical static true value.
#[must_use]
pub const fn truth() -> Word {
    Word::TRUE
}
