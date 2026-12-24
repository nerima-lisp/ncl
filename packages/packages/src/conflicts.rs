use crate::PackageConflicts;
use ncl_hash_tables::HashTable;
use ncl_object::package::EXTERNAL;
use ncl_object::{FindStatus, ObjectError, Package, ThreadContext, Word, car, cdr, get, widetag};

impl PackageConflicts for Package {
    fn users_in_conflict(
        self,
        ctx: &mut ThreadContext,
        name: Word,
        symbol: Word,
    ) -> Result<Vec<(Word, Word)>, ObjectError> {
        let mut in_conflict = Vec::new();
        if external_symbol(ctx, self.as_word(), name)? == Some(symbol) {
            return Ok(in_conflict);
        }
        for user in members(ctx, self.used_by_list(ctx)?)? {
            let seen = other_symbol_seen(ctx, Self::from_word(user), name, symbol, self.as_word())?;
            in_conflict.extend(seen.map(|seen| (user, seen)));
        }
        Ok(in_conflict)
    }

    fn symbols_in_conflict(
        self,
        ctx: &mut ThreadContext,
        used: Word,
    ) -> Result<Vec<Word>, ObjectError> {
        let mut in_conflict = Vec::new();
        if members(ctx, self.use_list(ctx)?)?.contains(&used) {
            return Ok(in_conflict);
        }
        for (name, exported) in external_symbols(ctx, used)? {
            if let Some((seen, _)) = self.find_symbol(ctx, name)?
                && seen != exported
                && !is_shadowing(ctx, self, seen)?
            {
                in_conflict.push(seen);
            }
        }
        Ok(in_conflict)
    }

    fn exports_conflict(
        self,
        ctx: &mut ThreadContext,
        other: Word,
        user: Option<Self>,
    ) -> Result<bool, ObjectError> {
        for (name, exported) in external_symbols(ctx, other)? {
            if external_symbol(ctx, self.as_word(), name)?.is_none_or(|own| own == exported) {
                continue;
            }
            if let Some(user) = user
                && shadows(ctx, user, name)?
            {
                continue;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn replacement_after_unintern(
        self,
        ctx: &mut ThreadContext,
        name: Word,
    ) -> Result<Option<Word>, ObjectError> {
        let Some((removed, _)) = self.find_symbol(ctx, name)? else {
            return Ok(None);
        };
        if !is_shadowing(ctx, self, removed)? {
            return Ok(None);
        }
        let mut revealed = Vec::new();
        for used in members(ctx, self.use_list(ctx)?)? {
            if let Some(symbol) = external_symbol(ctx, used, name)?
                && !revealed.contains(&symbol)
            {
                revealed.push(symbol);
            }
        }
        if revealed.len() < 2 {
            return Ok(None);
        }
        Ok(revealed.into_iter().find(|symbol| *symbol != removed))
    }
}

/// The symbol called `name` that `user` sees and does not shadow, if some symbol of that name other
/// than `symbol` reaches it from elsewhere than `exporter`.
fn other_symbol_seen(
    ctx: &mut ThreadContext,
    user: Package,
    name: Word,
    symbol: Word,
    exporter: Word,
) -> Result<Option<Word>, ObjectError> {
    let Some((seen, status)) = user.find_symbol(ctx, name)? else {
        return Ok(None);
    };
    if status != FindStatus::Inherited {
        let conflicts = seen != symbol && !is_shadowing(ctx, user, seen)?;
        return Ok(conflicts.then_some(seen));
    }
    for used in members(ctx, user.use_list(ctx)?)? {
        if used != exporter
            && external_symbol(ctx, used, name)?.is_some_and(|exported| exported != symbol)
        {
            return Ok(Some(seen));
        }
    }
    Ok(None)
}

fn shadows(ctx: &mut ThreadContext, package: Package, name: Word) -> Result<bool, ObjectError> {
    package
        .find_symbol(ctx, name)?
        .map_or(Ok(false), |(symbol, _)| is_shadowing(ctx, package, symbol))
}

fn is_shadowing(ctx: &ThreadContext, package: Package, symbol: Word) -> Result<bool, ObjectError> {
    Ok(members(ctx, package.shadowing_symbols(ctx)?)?.contains(&symbol))
}

fn external_table(ctx: &ThreadContext, package: Word) -> Result<HashTable, ObjectError> {
    get(ctx, package, widetag::PACKAGE, EXTERNAL).map(HashTable::from_word)
}

fn external_symbol(
    ctx: &mut ThreadContext,
    package: Word,
    name: Word,
) -> Result<Option<Word>, ObjectError> {
    external_table(ctx, package)?.get(ctx, name)
}

/// The names and symbols that `package` exports.
fn external_symbols(ctx: &ThreadContext, package: Word) -> Result<Vec<(Word, Word)>, ObjectError> {
    let mut symbols = Vec::new();
    external_table(ctx, package)?
        .for_each_entry(ctx, |name, symbol| symbols.push((name, symbol)))?;
    Ok(symbols)
}

fn members(ctx: &ThreadContext, mut list: Word) -> Result<Vec<Word>, ObjectError> {
    let mut members = Vec::new();
    while list != Word::NIL {
        members.push(car(ctx, list).map_err(|_| ObjectError::Layout)?);
        list = cdr(ctx, list).map_err(|_| ObjectError::Layout)?;
    }
    Ok(members)
}
