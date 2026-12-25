use crate::layout::{symbol_flag, symbol_offset, widetag};
use crate::runtime::RootedWord;
use crate::{CellError, LispError, ObjectError, ThreadContext, Word};
use ncl_sys::{LowTag, StorageCondition};
use std::sync::{Arc, Mutex};

/// Names and home package of the immediate symbols NIL and T.
#[derive(Debug)]
pub struct CanonicalSymbols {
    nil_name: RootedWord,
    true_name: RootedWord,
    package: RootedWord,
    nil_cells: RootedWord,
    true_cells: RootedWord,
}
pub type SharedCanonicalSymbols = Arc<Mutex<Option<CanonicalSymbols>>>;

/// NIL and T are immediate words rather than heap symbols. Make those words the
/// symbols `COMMON-LISP` holds, and keep the names their accessors report.
pub fn initialize_canonical_symbols(
    ctx: &mut ThreadContext,
    runtime: &crate::Runtime,
) -> Result<(), ObjectError> {
    let package = runtime
        .find_package(ctx, "COMMON-LISP")
        .ok_or(ObjectError::Layout)?;
    let package = RootedWord::new(&runtime.heap, package);
    let nil_name = export_canonical_symbol(ctx, runtime, &package, &['N', 'I', 'L'], Word::NIL)?;
    let true_name = export_canonical_symbol(ctx, runtime, &package, &['T'], Word::TRUE)?;
    let nil_cells = make_cell_symbol(ctx, runtime, &nil_name)?;
    let true_cells = make_cell_symbol(ctx, runtime, &true_name)?;
    *runtime
        .canonical_symbols
        .lock()
        .map_err(|_| ObjectError::Layout)? = Some(CanonicalSymbols {
        nil_name,
        true_name,
        package,
        nil_cells,
        true_cells,
    });
    Ok(())
}

fn make_cell_symbol(
    ctx: &mut ThreadContext,
    runtime: &crate::Runtime,
    name: &RootedWord,
) -> Result<RootedWord, ObjectError> {
    let symbol = crate::make_symbol(ctx, runtime, name.get())?;
    Ok(RootedWord::new(&runtime.heap, symbol))
}

/// The heap symbol whose cells compiled code addresses for `symbol`.
///
/// Compiled code loads a named symbol's value and function cells directly, which
/// the immediate words NIL and T do not have.
///
/// # Errors
/// Returns a layout error before the canonical symbols are initialized.
pub fn cell_symbol(ctx: &ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    if symbol == Word::NIL {
        return canonical_symbols(ctx, |symbols| symbols.nil_cells.get());
    }
    if symbol == Word::TRUE {
        return canonical_symbols(ctx, |symbols| symbols.true_cells.get());
    }
    Ok(symbol)
}

/// The symbol whose cells `cells` holds: the inverse of [`cell_symbol`].
///
/// A symbol that compiled code hands back to Lisp has to go through this, so that
/// a cell symbol is never observable.
#[must_use]
pub fn cell_owner(ctx: &ThreadContext, cells: Word) -> Word {
    // Before the canonical symbols exist there are no cell symbols either.
    canonical_symbols(ctx, |symbols| {
        if cells == symbols.nil_cells.get() {
            Word::NIL
        } else if cells == symbols.true_cells.get() {
            Word::TRUE
        } else {
            cells
        }
    })
    .unwrap_or(cells)
}

fn export_canonical_symbol(
    ctx: &mut ThreadContext,
    runtime: &crate::Runtime,
    package: &RootedWord,
    name: &[char],
    symbol: Word,
) -> Result<RootedWord, ObjectError> {
    let name = crate::make_string(ctx, runtime, name)?;
    let name = RootedWord::new(&runtime.heap, name);
    crate::Package::from_word(package.get()).insert_external(ctx, runtime, name.get(), symbol)?;
    Ok(name)
}

const fn is_canonical(symbol: Word) -> bool {
    matches!(symbol, Word::NIL | Word::TRUE)
}

fn canonical_symbols<T>(
    ctx: &ThreadContext,
    read: impl FnOnce(&CanonicalSymbols) -> T,
) -> Result<T, ObjectError> {
    ctx.canonical_symbols
        .as_ref()
        .ok_or(ObjectError::Layout)?
        .lock()
        .map_err(|_| ObjectError::Layout)?
        .as_ref()
        .map(read)
        .ok_or(ObjectError::Layout)
}

fn symbol_slot(ctx: &ThreadContext, symbol: Word, slot: usize) -> Result<Word, ObjectError> {
    validate_symbol(ctx, symbol)?;
    if is_canonical(symbol) {
        return Ok(if slot == symbol_offset::VALUE {
            symbol
        } else if slot == symbol_offset::FLAGS {
            Word::fixnum(i64::from(symbol_flag::CONSTANT))
        } else {
            Word::NIL
        });
    }
    ncl_sys::read_object_word(&ctx.thread, symbol, slot)
        .ok_or(ObjectError::Storage(StorageCondition::ThreadNotRegistered))
}

fn validate_symbol(ctx: &ThreadContext, symbol: Word) -> Result<(), ObjectError> {
    if !is_canonical(symbol)
        && (symbol.lowtag() != LowTag::OtherPointer as u8
            || ncl_sys::object_widetag(&ctx.thread, symbol) != Some(widetag::SYMBOL))
    {
        return Err(ObjectError::TypeError);
    }
    Ok(())
}

/// Read a symbol's value cell.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_value(ctx: &ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    symbol_slot(ctx, symbol, symbol_offset::VALUE)
}

/// Read a symbol's value cell, signaling `UNBOUND-VARIABLE` when it has none.
///
/// This is the check a user-facing read (a free variable reference, or
/// `SYMBOL-VALUE`) must perform; [`symbol_value`] itself stays a raw
/// accessor, because callers that save and restore a binding (`progv`, a
/// dynamic `let`) need to see and reinstate the unbound sentinel too.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol. When the
/// symbol has no value, records a pending `unbound-variable` condition
/// (naming `symbol`) and returns [`ObjectError::TypeError`].
pub fn bound_symbol_value(ctx: &mut ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    let value = symbol_value(ctx, symbol)?;
    // check-added-lines: allow(unbound) this is the unbound check itself
    if value == Word::UNBOUND {
        ctx.set_pending_lisp_error(LispError::CellError(CellError::UnboundVariable {
            name: symbol,
        }));
        return Err(ObjectError::TypeError);
    }
    Ok(value)
}

/// Set a symbol's value cell.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_value(
    ctx: &mut ThreadContext,
    symbol: Word,
    value: Word,
) -> Result<(), ObjectError> {
    symbol_slot(ctx, symbol, symbol_offset::VALUE)?;
    if is_canonical(symbol)
        || !ncl_sys::write_object_word(&mut ctx.thread, symbol, symbol_offset::VALUE, value)
    {
        return Err(ObjectError::TypeError);
    }
    ncl_sys::write_barrier(
        core::ptr::NonNull::from(ctx.thread.as_mut()),
        symbol,
        symbol_offset::VALUE,
    );
    Ok(())
}

/// Read a symbol's function cell.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_function(ctx: &ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    validate_symbol(ctx, symbol)?;
    if is_canonical(symbol) {
        return Ok(Word::UNBOUND); // check-added-lines: allow(unbound) NIL and T name no function
    }
    ncl_sys::load_object_word_acquire(
        &ctx.thread,
        symbol,
        ncl_sys::AtomicObjectWordCell::SymbolFunction,
    )
    .ok_or(ObjectError::Storage(StorageCondition::ThreadNotRegistered))
}

/// Read a symbol's property list.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_plist(ctx: &ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    symbol_slot(ctx, symbol, symbol_offset::PLIST)
}

/// Set a symbol's property list.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_plist(
    ctx: &mut ThreadContext,
    symbol: Word,
    plist: Word,
) -> Result<(), ObjectError> {
    symbol_slot(ctx, symbol, symbol_offset::PLIST)?;
    if is_canonical(symbol)
        || !ncl_sys::write_object_word(&mut ctx.thread, symbol, symbol_offset::PLIST, plist)
    {
        return Err(ObjectError::TypeError);
    }
    ncl_sys::write_barrier(
        core::ptr::NonNull::from(ctx.thread.as_mut()),
        symbol,
        symbol_offset::PLIST,
    );
    Ok(())
}

/// The form that the global symbol macro named `symbol` expands to.
///
/// `DEFINE-SYMBOL-MACRO` records it on the property list under
/// `NCL::SYMBOL-MACRO`. The search ends where a program made that list improper
/// or circular.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn global_symbol_macro(
    ctx: &mut ThreadContext,
    runtime: &crate::Runtime,
    symbol: Word,
) -> Result<Option<Word>, ObjectError> {
    let mut plist = symbol_plist(ctx, symbol)?;
    if !plist.is_cons() {
        return Ok(None);
    }
    let Some(package) = runtime.find_package(ctx, "NCL") else {
        return Ok(None);
    };
    let Some((property, _)) =
        crate::Package::from_word(package).find_symbol_by_name(ctx, "SYMBOL-MACRO")?
    else {
        return Ok(None);
    };
    let mut checkpoint = plist;
    let mut steps = 0_usize;
    let mut limit = 1_usize;
    while plist.is_cons() {
        let rest = crate::cdr(ctx, plist)?;
        if !rest.is_cons() {
            break;
        }
        if crate::car(ctx, plist)? == property {
            return crate::car(ctx, rest).map(Some);
        }
        plist = crate::cdr(ctx, rest)?;
        if plist == checkpoint {
            break;
        }
        steps += 1;
        if steps == limit {
            checkpoint = plist;
            steps = 0;
            limit = limit.saturating_mul(2);
        }
    }
    Ok(None)
}

/// Read a symbol's name object.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_name(ctx: &ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    if symbol == Word::NIL {
        return canonical_symbols(ctx, |symbols| symbols.nil_name.get());
    }
    if symbol == Word::TRUE {
        return canonical_symbols(ctx, |symbols| symbols.true_name.get());
    }
    symbol_slot(ctx, symbol, symbol_offset::NAME)
}

/// Read a symbol's home package.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_package(ctx: &ThreadContext, symbol: Word) -> Result<Word, ObjectError> {
    if is_canonical(symbol) {
        return canonical_symbols(ctx, |symbols| symbols.package.get());
    }
    symbol_slot(ctx, symbol, symbol_offset::PACKAGE)
}

/// Read a symbol's flags word as a raw bitmask.
///
/// NIL and T read as constants.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_flags(ctx: &ThreadContext, symbol: Word) -> Result<u32, ObjectError> {
    let word = symbol_slot(ctx, symbol, symbol_offset::FLAGS)?;
    word.as_fixnum().map_or(Ok(0), |bits| {
        u32::try_from(bits).map_err(|_| ObjectError::Layout)
    })
}

/// Whether a symbol's special bit is set.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_is_special(ctx: &ThreadContext, symbol: Word) -> Result<bool, ObjectError> {
    Ok(symbol_flags(ctx, symbol)? & symbol_flag::SPECIAL != 0)
}

/// Whether a symbol's constant bit is set.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_is_constant(ctx: &ThreadContext, symbol: Word) -> Result<bool, ObjectError> {
    Ok(symbol_flags(ctx, symbol)? & symbol_flag::CONSTANT != 0)
}

/// Whether a symbol's macro bit is set.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_is_macro(ctx: &ThreadContext, symbol: Word) -> Result<bool, ObjectError> {
    Ok(symbol_flags(ctx, symbol)? & symbol_flag::MACRO != 0)
}

/// Whether a symbol's package-lock bit is set.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_is_package_locked(ctx: &ThreadContext, symbol: Word) -> Result<bool, ObjectError> {
    Ok(symbol_flags(ctx, symbol)? & symbol_flag::PACKAGE_LOCKED != 0)
}

/// Whether a symbol names a special operator.
///
/// # Errors
/// Returns a type or storage error when the word is not a symbol.
pub fn symbol_is_special_operator(ctx: &ThreadContext, symbol: Word) -> Result<bool, ObjectError> {
    Ok(symbol_flags(ctx, symbol)? & symbol_flag::SPECIAL_OPERATOR != 0)
}

/// Set or clear a symbol's special-operator bit.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_special_operator(
    ctx: &mut ThreadContext,
    symbol: Word,
    value: bool,
) -> Result<(), ObjectError> {
    set_symbol_flag(ctx, symbol, symbol_flag::SPECIAL_OPERATOR, value)
}

/// Set or clear a symbol's special bit.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_special(
    ctx: &mut ThreadContext,
    symbol: Word,
    value: bool,
) -> Result<(), ObjectError> {
    set_symbol_flag(ctx, symbol, symbol_flag::SPECIAL, value)
}

/// Set or clear a symbol's constant bit.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_constant(
    ctx: &mut ThreadContext,
    symbol: Word,
    value: bool,
) -> Result<(), ObjectError> {
    set_symbol_flag(ctx, symbol, symbol_flag::CONSTANT, value)
}

/// Set or clear a symbol's macro bit.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_macro(
    ctx: &mut ThreadContext,
    symbol: Word,
    value: bool,
) -> Result<(), ObjectError> {
    set_symbol_flag(ctx, symbol, symbol_flag::MACRO, value)
}

/// Set or clear a symbol's package-lock bit.
///
/// # Errors
/// Returns a type or storage error when the word is not a mutable symbol.
pub fn set_symbol_package_locked(
    ctx: &mut ThreadContext,
    symbol: Word,
    value: bool,
) -> Result<(), ObjectError> {
    set_symbol_flag(ctx, symbol, symbol_flag::PACKAGE_LOCKED, value)
}

fn set_symbol_flag(
    ctx: &mut ThreadContext,
    symbol: Word,
    bit: u32,
    value: bool,
) -> Result<(), ObjectError> {
    let current = symbol_slot(ctx, symbol, symbol_offset::FLAGS)?;
    if is_canonical(symbol) {
        return Err(ObjectError::TypeError);
    }
    let bits = current.as_fixnum().ok_or(ObjectError::TypeError)?;
    let bits = u32::try_from(bits).map_err(|_| ObjectError::Layout)?;
    let next = if value { bits | bit } else { bits & !bit };
    if !ncl_sys::write_object_word(
        &mut ctx.thread,
        symbol,
        symbol_offset::FLAGS,
        Word::fixnum(i64::from(next)),
    ) {
        return Err(ObjectError::TypeError);
    }
    ncl_sys::write_barrier(
        core::ptr::NonNull::from(ctx.thread.as_mut()),
        symbol,
        symbol_offset::FLAGS,
    );
    Ok(())
}
