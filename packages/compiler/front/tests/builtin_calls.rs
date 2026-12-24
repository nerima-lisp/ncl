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

const ENTRIES: [(&str, usize, &str); 31] = [
    ("+", 2, "+"),
    ("-", 2, "-"),
    ("*", 2, "*"),
    ("<", 2, "<"),
    ("1+", 1, "1+"),
    ("1-", 1, "1-"),
    ("CONS", 2, "CONS"),
    ("=", 2, "%=-2"),
    ("/=", 2, "%/=-2"),
    (">", 2, "%>-2"),
    (">=", 2, "%>=-2"),
    ("<=", 2, "%<=-2"),
    ("LOGAND", 2, "%LOGAND-2"),
    ("LOGIOR", 2, "%LOGIOR-2"),
    ("LOGXOR", 2, "%LOGXOR-2"),
    ("REM", 2, "%REM-2"),
    ("MOD", 2, "%MOD-2"),
    ("ZEROP", 1, "%ZEROP-1"),
    ("PLUSP", 1, "%PLUSP-1"),
    ("MINUSP", 1, "%MINUSP-1"),
    ("ODDP", 1, "%ODDP-1"),
    ("EVENP", 1, "%EVENP-1"),
    ("EQ", 2, "%EQ-2"),
    ("EQL", 2, "%EQL-2"),
    ("NULL", 1, "%NULL-1"),
    ("NOT", 1, "%NOT-1"),
    ("ATOM", 1, "%ATOM-1"),
    ("CONSP", 1, "%CONSP-1"),
    ("RPLACA", 2, "%RPLACA-2"),
    ("RPLACD", 2, "%RPLACD-2"),
    ("CAR", 1, "car"),
];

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
    for (name, count, entry) in ENTRIES {
        let operator = fx.cl(name);
        let form = call(&mut fx, operator, count);
        assert_eq!(direct_entries(&mut fx, form), [entry], "{name}");
    }
}

#[test]
fn another_argument_count_is_an_ordinary_call() {
    let mut fx = Fixture::new();
    for (name, count, _) in ENTRIES {
        let operator = fx.cl(name);
        let form = call(&mut fx, operator, count + 1);
        assert_eq!(direct_entries(&mut fx, form), [""; 0], "{name}");
    }
}

#[test]
fn a_symbol_of_another_package_is_an_ordinary_call() {
    let mut fx = Fixture::new();
    for (name, count, _) in ENTRIES {
        let operator = fx.user(name);
        let form = call(&mut fx, operator, count);
        assert_eq!(direct_entries(&mut fx, form), [""; 0], "{name}");
    }
}

#[test]
fn a_local_function_of_the_same_name_is_called_instead() {
    let mut fx = Fixture::new();
    for (name, count, entry) in ENTRIES {
        let operator = fx.cl(name);
        let definition = fx.list(&[operator, Word::NIL]);
        let definitions = fx.list(&[definition]);
        let body = call(&mut fx, operator, count);
        let form = fx.form("FLET", &[definitions, body]);
        // The local function's own lowering names its arity check.
        let entries = direct_entries(&mut fx, form);
        assert!(!entries.iter().any(|used| used == entry), "{name}");
    }
}
