//! Contracts of `FunctionLowerer` that no source form reaches.
#![expect(
    clippy::expect_used,
    reason = "Each expect names the builder step a valid fixture depends on."
)]

use ncl_ir::{BlockId, Terminator, Ty};

use super::FunctionLowerer;
use crate::symbols::SymbolRef;

#[test]
fn a_switch_records_every_case_and_the_default_as_successors() {
    let mut f = FunctionLowerer::entry("switch");
    let first = f.create_block(Vec::new());
    let second = f.create_block(Vec::new());
    let default = f.create_block(Vec::new());
    f.position(BlockId(0)).expect("entry block");
    let value = f.nil().expect("nil");
    f.terminate(Terminator::Switch {
        value,
        cases: vec![(0, first, Vec::new()), (1, second, Vec::new())],
        default,
        default_args: Vec::new(),
    })
    .expect("switch");
    assert_eq!(f.successors(BlockId(0)), [first, second, default]);
    assert!(f.enter_join(first).expect("reached join"));
    assert!(!f.is_terminated());
}

#[test]
fn an_unknown_block_is_refused() {
    let mut f = FunctionLowerer::entry("unknown");
    assert!(f.position(BlockId(7)).is_err());
    assert!(f.enter_join(BlockId(7)).is_err());
}

#[test]
fn an_operation_after_a_terminator_opens_an_unreached_block() {
    let mut f = FunctionLowerer::entry("closed");
    let value = f.nil().expect("nil");
    f.return_value(value).expect("return");
    f.one(ncl_ir::OpKind::LoadArg { index: 0 }, Ty::Word)
        .expect("operation");
    assert_ne!(f.current_block(), BlockId(0));
    assert!(!f.is_terminated());
}

#[test]
fn a_symbol_with_neither_a_package_nor_an_identity_is_refused() {
    let mut f = FunctionLowerer::entry("symbol");
    let symbol = SymbolRef {
        package: None,
        name: "X".to_owned(),
        uninterned: None,
    };
    assert!(f.symbol(&symbol).is_err());
}
