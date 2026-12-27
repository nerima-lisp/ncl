//! `NCL-MOP` exports the metaobject protocol names its ownership table assigns.

#![expect(clippy::unwrap_used, reason = "Tests assert on package registration.")]

use std::collections::BTreeSet;

use ncl_object::{FindStatus, Package, Runtime, ThreadContext};

const OWNERSHIP: &str = include_str!("../ownership.tsv");
const COMMON_LISP: &str = include_str!("../../../conformance/ownership/common-lisp.tsv");

fn setup() -> (Runtime, ThreadContext) {
    let runtime = Runtime::new().unwrap();
    let mut ctx = ThreadContext::new();
    ctx.register(&runtime).unwrap();
    ncl_clos::register(&runtime, &mut ctx).unwrap();
    (runtime, ctx)
}

fn owned_names() -> BTreeSet<&'static str> {
    let standard: BTreeSet<_> = COMMON_LISP
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    OWNERSHIP
        .lines()
        .filter_map(|line| line.strip_prefix("NCL-MOP\t")?.split('\t').next())
        .filter(|name| !standard.contains(name))
        .collect()
}

#[test]
fn owned_names_are_external() {
    let (runtime, mut ctx) = setup();
    let names = owned_names();
    assert_eq!(names.len(), 83);
    let package = Package::from_word(runtime.find_package(&ctx, "NCL-MOP").unwrap());
    for name in names {
        let (symbol, status) = package
            .find_symbol_by_name(&mut ctx, name)
            .unwrap()
            .unwrap_or_else(|| panic!("{name} is missing"));
        assert_eq!(status, FindStatus::External, "{name}");
        assert_eq!(
            ncl_object::symbol_package(&ctx, symbol).unwrap(),
            package.as_word(),
            "{name}"
        );
    }
}

#[test]
fn owned_names_are_absent_from_common_lisp() {
    let (runtime, mut ctx) = setup();
    let package = Package::from_word(runtime.find_package(&ctx, "COMMON-LISP").unwrap());
    for name in owned_names() {
        assert_eq!(
            package.find_symbol_by_name(&mut ctx, name),
            Ok(None),
            "{name}"
        );
    }
}

#[test]
fn registration_reports_a_locked_package() {
    let (runtime, mut ctx) = setup();
    let package = Package::from_word(runtime.find_package(&ctx, "NCL-MOP").unwrap());
    package.set_locked(&mut ctx, true).unwrap();
    assert!(ncl_clos::register(&runtime, &mut ctx).is_err());
}
