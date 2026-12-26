//! Lowering of two-stage list accessors to checked primitives.

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;
use ncl_compiler_front::lower_toplevel;
use ncl_ir::{OpKind, Prim, verify};

#[test]
fn composed_accessors_lower_in_evaluation_order() {
    for (name, expected) in [
        ("CAAR", [Prim::Car, Prim::Car]),
        ("CADR", [Prim::Cdr, Prim::Car]),
        ("CDAR", [Prim::Car, Prim::Cdr]),
        ("CDDR", [Prim::Cdr, Prim::Cdr]),
    ] {
        let mut fixture = Fixture::new();
        let argument = fixture.user("pair");
        let form = fixture.form(name, &[argument]);
        let expression = fixture
            .expand(form)
            .unwrap_or_else(|error| panic!("expand {name}: {error}"));
        let lowered = lower_toplevel(&expression)
            .unwrap_or_else(|error| panic!("lower {name}: {error}"));
        assert!(verify(&lowered.entry).is_ok(), "{name}");
        let operations: Vec<_> = lowered
            .entry
            .blocks
            .iter()
            .flat_map(|block| &block.ops)
            .filter_map(|operation| match &operation.kind {
                OpKind::Prim { op, .. } => Some(op.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(operations, expected, "{name}");
    }
}
