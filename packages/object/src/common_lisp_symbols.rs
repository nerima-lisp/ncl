pub(crate) const COMMON_LISP_SYMBOLS: &str = include_str!("common_lisp_symbols.txt");

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::hash_table::HashTable;
    use crate::package::{EXTERNAL, FindStatus};
    use crate::{ObjectError, Package, Runtime, ThreadContext, Word, get, widetag};

    use super::COMMON_LISP_SYMBOLS;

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
