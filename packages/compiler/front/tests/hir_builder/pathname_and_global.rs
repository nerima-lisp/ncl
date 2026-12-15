use ncl_compiler_front::{Expr, Literal, Operator, SymbolRef};
use ncl_hir::{CallTarget, Literal as HirLiteral, NodeKind};

use super::common::{TestResult, build, context};

#[test]
fn global_call_preserves_target_and_shared_pathname_argument() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(143);
    let expr = Expr::Call {
        operator: Operator::GlobalName(SymbolRef::interned("COMMON-LISP", "PATHNAME")),
        arguments: vec![Expr::Constant(Literal::SharedPathname {
            identity: 7,
            namestring: "λ/file".chars().collect(),
        })],
    };
    let form = build(&mut builder, id, &expr, "global pathname call")?;
    assert!(form.nodes().iter().any(|(_, node)| matches!(
        &node.kind,
        NodeKind::Literal(HirLiteral::Pathname(chars)) if chars.iter().collect::<String>() == "λ/file"
    )));
    assert!(form.nodes().iter().any(|(_, node)| match &node.kind {
        NodeKind::Call {
            target: CallTarget::Global(symbol),
            arguments,
        } => {
            arguments.len() == 1
                && builder.symbols().get(*symbol).is_some_and(|name| {
                    name.package() == Some("COMMON-LISP") && name.name() == "PATHNAME"
                })
        }
        _ => false,
    }));
    Ok(())
}
