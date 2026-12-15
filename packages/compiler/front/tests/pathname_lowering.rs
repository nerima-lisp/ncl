//! Pathname literal lowering and shared identity.

use ncl_compiler_front::{Expr, Literal, lower_toplevel};
use ncl_ir::{Constant, StructureKind, verify};

#[test]
fn pathname_literals_preserve_names_and_shared_identity() {
    let shared = Literal::SharedPathname {
        identity: 42,
        namestring: "λ/file".chars().collect(),
    };
    let direct = lower_toplevel(&Expr::Constant(shared.clone()))
        .unwrap_or_else(|error| panic!("direct lowering failed: {error:?}"));
    assert!(verify(&direct.entry).is_ok());
    assert!(
        direct
            .entry
            .constants
            .iter()
            .any(|constant| matches!(constant, Constant::LiteralObject { identity: 42, .. }))
    );
    let expr = Expr::Constant(Literal::Vector(vec![
        Literal::Pathname("other".chars().collect()),
        shared.clone(),
        shared,
    ]));
    let lowered =
        lower_toplevel(&expr).unwrap_or_else(|error| panic!("lowering failed: {error:?}"));
    assert!(verify(&lowered.entry).is_ok());
    let constants = &lowered.entry.constants;
    let elements = constants
        .iter()
        .find_map(|constant| match constant {
            Constant::Structure {
                kind: StructureKind::SimpleVector,
                elements,
            } => Some(elements),
            _ => None,
        })
        .unwrap_or_else(|| panic!("vector descriptor missing"));
    let [_, first, second] = elements.as_slice() else {
        panic!("expected three vector elements");
    };
    let resolve = |index: &ncl_ir::ConstantIndex| {
        constants.get(usize::try_from(index.0).unwrap_or_else(|error| panic!("index: {error}")))
    };
    assert!(matches!((resolve(first), resolve(second)),
        (Some(Constant::Object(left)), Some(Constant::Object(right))) if left == right
    ));
    assert!(constants.iter().any(
        |constant| matches!(constant, Constant::StringBytes(bytes) if bytes == "λ/file".as_bytes())
    ));
    assert!(
        constants
            .iter()
            .any(|constant| matches!(constant, Constant::StringBytes(bytes) if bytes == b"other"))
    );
    assert_eq!(
        constants
            .iter()
            .filter(|constant| matches!(constant, Constant::LiteralObject { identity: 42, .. }))
            .count(),
        1
    );
    assert_eq!(
        constants
            .iter()
            .filter(|constant| matches!(
                constant,
                Constant::Structure {
                    kind: StructureKind::Pathname,
                    ..
                }
            ))
            .count(),
        2
    );
}

#[test]
fn direct_pathname_calls_the_pathname_function_with_its_namestring() {
    let expr = Expr::Constant(Literal::Pathname("λ/file".chars().collect()));
    let lowered =
        lower_toplevel(&expr).unwrap_or_else(|error| panic!("lowering failed: {error:?}"));
    assert!(verify(&lowered.entry).is_ok());
    assert!(lowered.entry.constants.iter().any(
        |constant| matches!(constant, Constant::StringBytes(bytes) if bytes == "λ/file".as_bytes())
    ));
    assert!(lowered.entry.constants.iter().any(|constant| matches!(
        constant, Constant::Symbol { package, name } if package == "COMMON-LISP" && name == "PATHNAME"
    )));
    assert!(lowered.entry.blocks.iter().flat_map(|block| &block.ops).any(
        |op| matches!(&op.kind, ncl_ir::OpKind::CallClosure { named_symbol: Some(_), args, .. } if args.len() == 2)
    ));
}
