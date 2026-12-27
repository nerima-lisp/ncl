use std::sync::OnceLock;

use crate::{ObjectError, Package, Runtime, ThreadContext};

const COMMON_LISP_SYMBOLS: &str = include_str!("common_lisp_symbols.txt");

pub fn is_standard(name: &str) -> bool {
    static NAMES: OnceLock<Vec<&str>> = OnceLock::new();
    NAMES
        .get_or_init(|| COMMON_LISP_SYMBOLS.lines().collect())
        .binary_search(&name)
        .is_ok()
}

/// Intern the standard Common Lisp names after the standard library is registered.
///
/// # Errors
/// Returns an allocation or package error if a standard symbol cannot be interned.
pub fn intern_standard_common_lisp_symbols(
    ctx: &mut ThreadContext,
    runtime: &Runtime,
) -> Result<(), ObjectError> {
    let mut package = runtime.ensure_package(ctx, "COMMON-LISP")?;
    crate::with_root(ctx, &mut package, |ctx, package| {
        for name in COMMON_LISP_SYMBOLS.lines() {
            Package::from_word(*package).intern(ctx, runtime, name)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::hash_table::HashTable;
    use crate::package::{EXTERNAL, FindStatus};
    use crate::{HeapRootedWord, ObjectError, Package, Runtime, ThreadContext, Word, get, widetag};

    use super::{COMMON_LISP_SYMBOLS, intern_standard_common_lisp_symbols};

    #[test]
    fn initialization_propagates_unregistered_context_error() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        assert_eq!(
            intern_standard_common_lisp_symbols(&mut ctx, &runtime),
            Err(ObjectError::TypeError)
        );
        Ok(())
    }

    #[test]
    fn initialization_propagates_locked_package_error() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        let package = runtime.ensure_package(&mut ctx, "COMMON-LISP")?;
        let package = HeapRootedWord::new(&ctx, package)?;
        Package::from_word(package.get()).set_locked(&mut ctx, true)?;
        assert_eq!(
            intern_standard_common_lisp_symbols(&mut ctx, &runtime),
            Err(ObjectError::TypeError)
        );
        assert!(Package::from_word(package.get()).is_locked(&ctx)?);
        Ok(())
    }

    #[test]
    fn standard_names_match_the_ansi_test_list() {
        let expected: BTreeSet<_> = include_str!("../tests/data/ansi-cl-symbol-names.txt")
            .lines()
            .collect();
        let names: Vec<_> = COMMON_LISP_SYMBOLS.lines().collect();
        let actual: BTreeSet<_> = names.iter().copied().collect();
        assert_eq!(names.len(), 978);
        assert_eq!(actual.len(), 978);
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(actual, expected);
    }

    #[test]
    fn common_lisp_exports_exactly_the_standard_symbols() -> Result<(), ObjectError> {
        let runtime = Runtime::new()?;
        let mut ctx = ThreadContext::new();
        ctx.register(&runtime)?;
        intern_standard_common_lisp_symbols(&mut ctx, &runtime)?;
        let package = Package::from_word(runtime.ensure_package(&mut ctx, "COMMON-LISP")?);
        for name in COMMON_LISP_SYMBOLS.lines() {
            assert!(
                matches!(
                    package.find_symbol_by_name(&mut ctx, name)?,
                    Some((_, FindStatus::External))
                ),
                "{name}"
            );
        }
        let table = HashTable::from_word(get(&ctx, package.as_word(), widetag::PACKAGE, EXTERNAL)?);
        let mut count = 0;
        table.for_each_entry(&ctx, |_, _| count += 1)?;
        assert_eq!(count, 978);
        assert_eq!(
            package.find_symbol_by_name(&mut ctx, "NIL")?,
            Some((Word::NIL, FindStatus::External))
        );
        assert_eq!(
            package.find_symbol_by_name(&mut ctx, "T")?,
            Some((Word::TRUE, FindStatus::External))
        );
        let (internal, status) = package.intern(&mut ctx, &runtime, "%NCL-PRIVATE-TEST")?;
        assert_eq!(status, FindStatus::Internal);
        assert_eq!(
            package.find_symbol_by_name(&mut ctx, "%NCL-PRIVATE-TEST")?,
            Some((internal, FindStatus::Internal))
        );
        let keyword = Package::from_word(runtime.ensure_package(&mut ctx, "KEYWORD")?);
        let (symbol, status) = keyword.intern(&mut ctx, &runtime, "NCL-KEYWORD-TEST")?;
        assert_eq!(status, FindStatus::External);
        assert_eq!(crate::symbol_value(&ctx, symbol)?, symbol);
        Ok(())
    }
}
