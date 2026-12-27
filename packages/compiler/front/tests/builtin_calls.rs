//! Which calls lower to a direct native entry, and which stay ordinary calls.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the fixture that failed."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_compiler_front::lower_toplevel;
use ncl_ir::{OpKind, verify};
use ncl_object::Word;

const CL: &str = "COMMON-LISP";
const EXT: &str = "NCL-EXT";

const ENTRIES: [(&str, &str, usize, &str); 45] = [
    (CL, "+", 2, "+"),
    (CL, "-", 2, "-"),
    (CL, "*", 2, "*"),
    (CL, "<", 2, "<"),
    (CL, "1+", 1, "1+"),
    (CL, "1-", 1, "1-"),
    (CL, "CONS", 2, "CONS"),
    (CL, "CODE-CHAR", 1, "%CODE-CHAR-1"),
    (CL, "=", 2, "%=-2"),
    (CL, "/=", 2, "%/=-2"),
    (CL, ">", 2, "%>-2"),
    (CL, ">=", 2, "%>=-2"),
    (CL, "<=", 2, "%<=-2"),
    (CL, "LOGAND", 2, "%LOGAND-2"),
    (CL, "LOGIOR", 2, "%LOGIOR-2"),
    (CL, "LOGXOR", 2, "%LOGXOR-2"),
    (CL, "REM", 2, "%REM-2"),
    (CL, "MOD", 2, "%MOD-2"),
    (CL, "ZEROP", 1, "%ZEROP-1"),
    (CL, "PLUSP", 1, "%PLUSP-1"),
    (CL, "MINUSP", 1, "%MINUSP-1"),
    (CL, "ODDP", 1, "%ODDP-1"),
    (CL, "EVENP", 1, "%EVENP-1"),
    (CL, "EQ", 2, "%EQ-2"),
    (CL, "EQL", 2, "%EQL-2"),
    (CL, "NULL", 1, "%NULL-1"),
    (CL, "NOT", 1, "%NOT-1"),
    (CL, "ATOM", 1, "%ATOM-1"),
    (CL, "CONSP", 1, "%CONSP-1"),
    (CL, "RPLACA", 2, "%RPLACA-2"),
    (CL, "RPLACD", 2, "%RPLACD-2"),
    (CL, "CAR", 1, "car"),
    (CL, "CDR", 1, "cdr"),
    (CL, "AREF", 2, "%AREF-2"),
    (CL, "AREF", 3, "%AREF-3"),
    (CL, "AREF", 4, "%AREF-4"),
    (EXT, "AREF-SET", 3, "%AREF-SET-3"),
    (EXT, "AREF-SET", 4, "%AREF-SET-4"),
    (EXT, "AREF-SET", 5, "%PACK-SUBSCRIPTS-3"),
    (EXT, "AREF-SET", 5, "%AREF-SET-PACKED-3"),
    (CL, "SVREF", 2, "%SVREF-2"),
    (EXT, "SVREF-SET", 3, "%SVREF-SET-3"),
    (CL, "%STRUCTURE-REF", 3, "%%STRUCTURE-REF-3"),
    (CL, "%STRUCTURE-SET", 4, "%%STRUCTURE-SET-4"),
    (CL, "%STRUCTURE-P", 2, "%%STRUCTURE-P-2"),
];

/// The entries `ENTRIES` lists for one call, in order.
fn listed(package: &str, name: &str, count: usize) -> Vec<&'static str> {
    ENTRIES
        .iter()
        .filter(|row| (row.0, row.1, row.2) == (package, name, count))
        .map(|row| row.3)
        .collect()
}

/// The direct entries named anywhere in the lowering of `form`, in order.
fn direct_entries(fx: &mut Fixture, form: Word) -> Vec<String> {
    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");
    verify(&lowered.entry).expect("verify");
    std::iter::once(&lowered.entry)
        .chain(&lowered.nested)
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.ops)
        .filter_map(|op| match &op.kind {
            OpKind::Builtin { name, .. } => Some(name.clone()),
            OpKind::Prim { op, .. } => Some(format!("{op:?}").to_lowercase()),
            _ => None,
        })
        .collect()
}

fn call(fx: &mut Fixture, operator: Word, count: usize) -> Word {
    let mut elements = vec![operator];
    elements.resize(count + 1, Word::fixnum(1));
    fx.list(&elements)
}

#[test]
fn each_listed_call_uses_its_entry() {
    let mut fx = Fixture::new();
    for (package, name, count, _) in ENTRIES {
        let operator = fx.intern(package, name);
        let form = call(&mut fx, operator, count);
        let entries = listed(package, name, count);
        assert_eq!(direct_entries(&mut fx, form), entries, "{name}");
    }
}

#[test]
fn another_argument_count_is_an_ordinary_call() {
    let mut fx = Fixture::new();
    for (package, name, count, _) in ENTRIES {
        let operator = fx.intern(package, name);
        let form = call(&mut fx, operator, count + 1);
        // `AREF` and `AREF-SET` have one entry per rank.
        let entries = listed(package, name, count + 1);
        assert_eq!(direct_entries(&mut fx, form), entries, "{name}");
    }
}

#[test]
fn a_symbol_of_another_package_is_an_ordinary_call() {
    let mut fx = Fixture::new();
    for (_, name, count, _) in ENTRIES {
        let operator = fx.user(name);
        let form = call(&mut fx, operator, count);
        assert_eq!(direct_entries(&mut fx, form), [""; 0], "{name}");
    }
}

#[test]
fn a_local_function_of_the_same_name_is_called_instead() {
    let mut fx = Fixture::new();
    for (package, name, count, entry) in ENTRIES {
        let operator = fx.intern(package, name);
        let definition = fx.list(&[operator, Word::NIL]);
        let definitions = fx.list(&[definition]);
        let body = call(&mut fx, operator, count);
        let form = fx.form("FLET", &[definitions, body]);
        // The local function's own lowering names its arity check.
        let entries = direct_entries(&mut fx, form);
        assert!(!entries.iter().any(|used| used == entry), "{name}");
    }
}

#[test]
fn three_subscript_store_has_a_safepoint_between_entries() {
    let mut fx = Fixture::new();
    let operator = fx.intern(EXT, "AREF-SET");
    let form = call(&mut fx, operator, 5);
    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");
    verify(&lowered.entry).expect("verify");
    let ops: Vec<_> = lowered
        .entry
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .collect();
    let pack = ops
        .iter()
        .position(
            |op| matches!(&op.kind, OpKind::Builtin { name, .. } if name == "%PACK-SUBSCRIPTS-3"),
        )
        .expect("pack");
    let store = ops
        .iter()
        .position(
            |op| matches!(&op.kind, OpKind::Builtin { name, .. } if name == "%AREF-SET-PACKED-3"),
        )
        .expect("store");
    assert!(pack < store);
    assert!(
        ops[pack + 1..store]
            .iter()
            .any(|op| matches!(op.kind, OpKind::Safepoint))
    );
}
