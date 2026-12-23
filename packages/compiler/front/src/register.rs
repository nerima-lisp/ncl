//! Registration of the symbols this crate owns.
//!
//! `register` interns every Phase 1 symbol the ownership table assigns to
//! `ncl-compiler-front` and registers the object each kind implies: the
//! `macro`, `constant`, `special`, and `special-operator` flag bits, a function object for each
//! `function`-kind row, and the `FUNCTION` class. The function and class
//! entries are `Word::UNBOUND` placeholders until `ncl-runtime` (L23) supplies
//! the real function objects and `ncl-clos` (L18) the real class.

use ncl_object::{
    ObjectError, Package, Runtime, ThreadContext, Word, make_cons, set_symbol_constant,
    set_symbol_macro, set_symbol_special, set_symbol_special_operator, set_symbol_value, with_root,
};

use crate::owned_symbols::{OWNED_SYMBOLS, OwnedSymbol, SymbolKind};

const LAMBDA_LIST_KEYWORDS: [&str; 8] = [
    "&ALLOW-OTHER-KEYS",
    "&AUX",
    "&BODY",
    "&ENVIRONMENT",
    "&KEY",
    "&OPTIONAL",
    "&REST",
    "&WHOLE",
];

/// Register every symbol this crate owns.
///
/// This is the per-crate registration entry point that `ncl-stdlib` calls in
/// dependency order. It creates an internal context, so callers pass only the
/// shared runtime, and it is idempotent.
///
/// # Errors
///
/// Returns an object-layer error when a package cannot be created or a symbol
/// cannot be interned or flagged.
pub fn register(runtime: &Runtime) -> Result<(), ObjectError> {
    let mut ctx = ThreadContext::new();
    ctx.register(runtime)?;
    for owned in OWNED_SYMBOLS {
        let package = runtime.ensure_package(&mut ctx, owned.package)?;
        let (symbol, _) = Package::from_word(package).intern(&mut ctx, runtime, owned.name)?;
        apply_kinds(&mut ctx, runtime, symbol, owned)?;
    }
    Ok(())
}

/// The number of symbols this crate owns.
#[must_use]
pub const fn owned_symbol_count() -> usize {
    OWNED_SYMBOLS.len()
}

/// Register the object each kind implies.
///
/// `macro`, `variable`, `constant`, and `special-operator` set a symbol flag bit, and `constant`
/// also sets the value of each constant this crate defines. Building a value can
/// allocate and move `symbol`, so the constant branch roots it. All updates to
/// `symbol` happen before any registry call. `function` and `class`/`condition`
/// register an object in the runtime registry, because the ownership gate
/// looks those up by name; the value is `Word::UNBOUND` until the owning lane supplies the real object.
/// `other` and `type` are interned only.
fn apply_kinds(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    mut symbol: Word,
    owned: &OwnedSymbol,
) -> Result<(), ObjectError> {
    for kind in owned.kinds {
        match kind {
            SymbolKind::Constant => {
                with_root(ctx, &mut symbol, |ctx, symbol| {
                    constant_value(ctx, runtime, owned.name)
                        .and_then(|value| {
                            value.map_or(Ok(()), |value| set_symbol_value(ctx, *symbol, value))
                        })
                        .and_then(|()| set_symbol_constant(ctx, *symbol, true))
                })?;
            }
            SymbolKind::Variable => set_symbol_special(ctx, symbol, true)?,
            SymbolKind::Macro => set_symbol_macro(ctx, symbol, true)?,
            SymbolKind::SpecialOperator => set_symbol_special_operator(ctx, symbol, true)?,
            SymbolKind::Function
            | SymbolKind::Class
            | SymbolKind::Condition
            | SymbolKind::Other
            | SymbolKind::Type => {}
        }
    }
    for kind in owned.kinds {
        match kind {
            SymbolKind::Function => {
                runtime.define_function(ctx, owned.package, owned.name, Word::UNBOUND)?;
            }
            SymbolKind::Class | SymbolKind::Condition => {
                runtime.define_class(ctx, owned.name, Word::UNBOUND)?;
            }
            SymbolKind::Constant
            | SymbolKind::Variable
            | SymbolKind::Macro
            | SymbolKind::Other
            | SymbolKind::SpecialOperator
            | SymbolKind::Type => {}
        }
    }
    Ok(())
}

/// The value of an owned constant, or `None` for a name without one.
fn constant_value(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
    name: &str,
) -> Result<Option<Word>, ObjectError> {
    if name == "CALL-ARGUMENTS-LIMIT" {
        Ok(Some(Word::fixnum(2000)))
    } else if name == "LAMBDA-PARAMETERS-LIMIT" {
        Ok(Some(Word::fixnum(256)))
    } else if name == "MULTIPLE-VALUES-LIMIT" {
        Ok(Some(Word::fixnum(20)))
    } else if name == "LAMBDA-LIST-KEYWORDS" {
        lambda_list_keywords(ctx, runtime).map(Some)
    } else {
        Ok(None)
    }
}

fn lambda_list_keywords(ctx: &mut ThreadContext, runtime: &Runtime) -> Result<Word, ObjectError> {
    LAMBDA_LIST_KEYWORDS
        .iter()
        .rev()
        .try_fold(Word::NIL, |mut list, name| {
            with_root(ctx, &mut list, |ctx, list| {
                runtime
                    .ensure_package(ctx, "COMMON-LISP")
                    .and_then(|package| Package::from_word(package).intern(ctx, runtime, name))
                    .and_then(|(mut keyword, _)| {
                        with_root(ctx, &mut keyword, |ctx, keyword| {
                            make_cons(ctx, runtime, *keyword, *list)
                        })
                    })
            })
        })
}

#[cfg(test)]
#[path = "register_tests.rs"]
mod tests;
