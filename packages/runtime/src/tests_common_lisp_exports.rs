use ncl_object::hash_table::HashTable;
use ncl_object::package::{EXTERNAL, FindStatus};
use ncl_object::{Package, get, widetag};

use crate::Runtime;

#[test]
fn runtime_exports_exactly_the_ansi_symbols() {
    let mut runtime = Runtime::new().unwrap_or_else(|error| panic!("runtime: {error}"));
    let package = Package::from_word(
        runtime
            .object
            .find_package(&runtime.context, "COMMON-LISP")
            .unwrap_or_else(|| panic!("COMMON-LISP missing")),
    );
    let names = include_str!("../../object/tests/data/ansi-cl-symbol-names.txt");
    for name in names.lines() {
        assert!(
            matches!(
                package.find_symbol_by_name(&mut runtime.context, name),
                Ok(Some((_, FindStatus::External)))
            ),
            "{name}"
        );
    }
    let table = HashTable::from_word(
        get(
            &runtime.context,
            package.as_word(),
            widetag::PACKAGE,
            EXTERNAL,
        )
        .unwrap_or_else(|error| panic!("external table: {error:?}")),
    );
    let mut count = 0;
    table
        .for_each_entry(&runtime.context, |_, _| count += 1)
        .unwrap_or_else(|error| panic!("external symbols: {error:?}"));
    assert_eq!(count, 978);
}
