use ncl_object::Word;

use super::common::{TestResult, context, expand_build};

#[test]
fn the_t_uses_any_type_from_front_literal() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(233);
    let input = fixture.form("THE", &[Word::TRUE, Word::fixnum(1)]);
    let (expr, form) = expand_build(&mut builder, &mut fixture, id, input, "(the t 1)")?;
    assert!(
        matches!(&expr, ncl_compiler_front::Expr::The { type_specifier, .. }
        if matches!(type_specifier.form(), ncl_compiler_front::Literal::T))
    );
    assert!(form.nodes().iter().any(|(_, node)| matches!(&node.kind,
        ncl_hir::NodeKind::TypeAssertion { asserted_type, .. }
            if form.types().get(*asserted_type).is_some_and(|ty| matches!(ty.kind(), ncl_hir::ClTypeKind::Any)))));
    Ok(())
}

#[test]
fn declaration_type_t_uses_any_type_from_front_literal() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(234);
    let x = fixture.user("X");
    let binding = fixture.list(&[x, Word::fixnum(1)]);
    let bindings = fixture.list(&[binding]);
    let type_name = fixture.cl("TYPE");
    let type_decl = fixture.list(&[type_name, Word::TRUE, x]);
    let declaration = fixture.form("DECLARE", &[type_decl]);
    let input = fixture.form("LET", &[bindings, declaration, x]);
    let (_, form) = expand_build(
        &mut builder,
        &mut fixture,
        id,
        input,
        "(let ((x 1)) (declare (type t x)) x)",
    )?;
    assert!(form.scope_metadata().values().flat_map(|scope| &scope.declarations).any(|decl|
        matches!(decl, ncl_hir::HirDeclaration::Type { type_id, .. }
            if form.types().get(*type_id).is_some_and(|ty| matches!(ty.kind(), ncl_hir::ClTypeKind::Any)))));
    Ok(())
}

#[test]
fn the_nil_uses_empty_type_from_front_literal() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(235);
    let f = fixture.user("F");
    let call = fixture.list(&[f]);
    let input = fixture.form("THE", &[Word::NIL, call]);
    let (expr, form) = expand_build(&mut builder, &mut fixture, id, input, "(the nil (f))")?;
    assert!(
        matches!(&expr, ncl_compiler_front::Expr::The { type_specifier, .. }
        if matches!(type_specifier.form(), ncl_compiler_front::Literal::Nil))
    );
    assert!(form.nodes().iter().any(|(_, node)| matches!(&node.kind,
        ncl_hir::NodeKind::TypeAssertion { asserted_type, .. }
            if form.types().get(*asserted_type).is_some_and(|ty| matches!(ty.kind(), ncl_hir::ClTypeKind::Empty)))));
    Ok(())
}

#[test]
fn optional_default_captures_outer_variable() -> TestResult<()> {
    default_captures_outer_variable("&OPTIONAL")
}

#[test]
fn key_default_captures_outer_variable() -> TestResult<()> {
    default_captures_outer_variable("&KEY")
}

#[test]
fn nested_lambda_default_captures_outer_variable() -> TestResult<()> {
    nested_default_captures_outer_variable(false)
}

#[test]
fn nested_local_function_default_captures_outer_variable() -> TestResult<()> {
    nested_default_captures_outer_variable(true)
}

fn nested_default_captures_outer_variable(local: bool) -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(236);
    let y = fixture.user("Y");
    let x = fixture.user("X");
    let z = fixture.user("Z");
    let optional = fixture.cl("&OPTIONAL");
    let inner_parameter = fixture.list(&[z, y]);
    let inner_parameters = fixture.list(&[optional, inner_parameter]);
    let inner = if local {
        let f = fixture.user("F");
        let definition = fixture.list(&[f, inner_parameters, z]);
        let definitions = fixture.list(&[definition]);
        let function = fixture.form("FUNCTION", &[f]);
        fixture.form("FLET", &[definitions, function])
    } else {
        let lambda = fixture.form("LAMBDA", &[inner_parameters, z]);
        fixture.form("FUNCTION", &[lambda])
    };
    let outer_parameter = fixture.list(&[x, inner]);
    let outer_parameters = fixture.list(&[optional, outer_parameter]);
    let outer_lambda = fixture.form("LAMBDA", &[outer_parameters, x]);
    let function = fixture.form("FUNCTION", &[outer_lambda]);
    let binding = fixture.list(&[y, Word::fixnum(1)]);
    let bindings = fixture.list(&[binding]);
    let input = fixture.form("LET", &[bindings, function]);
    let (_, form) = expand_build(
        &mut builder,
        &mut fixture,
        id,
        input,
        "nested default captures",
    )?;
    let lowered = ncl_hir::lower::lower(&form.verify(builder.symbols())?)?;
    let captures = lowered.entry.blocks.iter().flat_map(|block| &block.ops)
        .chain(lowered.nested.iter().flat_map(|function| &function.blocks).flat_map(|block| &block.ops))
        .filter(|op| matches!(&op.kind, ncl_ir::OpKind::MakeClosure { captures, .. } if captures.len() == 1))
        .count();
    assert_eq!(captures, 2);
    Ok(())
}

#[test]
fn aux_default_captures_outer_variable() -> TestResult<()> {
    default_captures_outer_variable("&AUX")
}

#[test]
fn local_function_default_captures_outer_variable() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(232);
    let y = fixture.user("Y");
    let x = fixture.user("X");
    let f = fixture.user("F");
    let optional = fixture.cl("&OPTIONAL");
    let parameter = fixture.list(&[x, y]);
    let parameters = fixture.list(&[optional, parameter]);
    let definition = fixture.list(&[f, parameters, x]);
    let definitions = fixture.list(&[definition]);
    let function = fixture.form("FUNCTION", &[f]);
    let local = fixture.form("FLET", &[definitions, function]);
    let binding = fixture.list(&[y, Word::fixnum(1)]);
    let bindings = fixture.list(&[binding]);
    let input = fixture.form("LET", &[bindings, local]);
    let (_, form) = expand_build(
        &mut builder,
        &mut fixture,
        id,
        input,
        "local function default",
    )?;
    let lowered = ncl_hir::lower::lower(&form.verify(builder.symbols())?)?;
    for function in &lowered.nested {
        ncl_ir::verify(function).map_err(|errors| format!("invalid nested MIR: {errors:?}"))?;
    }
    assert!(lowered.entry.blocks.iter().flat_map(|block| &block.ops).any(|op|
        matches!(&op.kind, ncl_ir::OpKind::MakeClosure { captures, .. } if captures.len() == 1)));
    Ok(())
}

fn default_captures_outer_variable(marker: &str) -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(231);
    let y = fixture.user("Y");
    let x = fixture.user("X");
    let optional = fixture.cl(marker);
    let parameter = fixture.list(&[x, y]);
    let parameters = fixture.list(&[optional, parameter]);
    let lambda = fixture.form("LAMBDA", &[parameters, x]);
    let function = fixture.form("FUNCTION", &[lambda]);
    let binding = fixture.list(&[y, Word::fixnum(1)]);
    let bindings = fixture.list(&[binding]);
    let input = fixture.form("LET", &[bindings, function]);
    let (_, form) = expand_build(
        &mut builder,
        &mut fixture,
        id,
        input,
        "default captures outer variable",
    )?;
    let lowered = ncl_hir::lower::lower(&form.verify(builder.symbols())?)?;
    ncl_ir::verify(&lowered.entry).map_err(|errors| format!("invalid MIR: {errors:?}"))?;
    for function in &lowered.nested {
        ncl_ir::verify(function).map_err(|errors| format!("invalid nested MIR: {errors:?}"))?;
    }
    assert!(lowered.entry.blocks.iter().flat_map(|block| &block.ops).any(|op|
        matches!(&op.kind, ncl_ir::OpKind::MakeClosure { captures, .. } if captures.len() == 1)));
    Ok(())
}

#[test]
fn cleanup_catch_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("catch", false)
}

#[test]
fn cleanup_unwind_protect_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("unwind", false)
}

#[test]
fn cleanup_progv_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("progv", false)
}

#[test]
fn conditional_exit_cleanup_catch_has_unique_handler_regions() -> TestResult<()> {
    cleanup_handler_regions("catch", true)
}

fn cleanup_handler_regions(kind: &str, exiting: bool) -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(230);
    let f = fixture.user("F");
    let call = fixture.list(&[f]);
    let cleanup = match kind {
        "catch" => {
            let k = fixture.user("K");
            let tag = fixture.form("QUOTE", &[k]);
            fixture.form("CATCH", &[tag, call])
        }
        "unwind" => {
            let d = fixture.user("D");
            let after = fixture.list(&[d]);
            fixture.form("UNWIND-PROTECT", &[call, after])
        }
        "progv" => {
            let a = fixture.user("A");
            let symbols = fixture.list(&[a]);
            let symbols = fixture.form("QUOTE", &[symbols]);
            let values = fixture.list(&[Word::fixnum(1)]);
            let values = fixture.form("QUOTE", &[values]);
            fixture.form("PROGV", &[symbols, values, call])
        }
        _ => return Err("unknown test case".into()),
    };
    let input = if exiting {
        let o = fixture.user("O");
        let c = fixture.user("C");
        let exit = fixture.form("RETURN-FROM", &[o, Word::fixnum(1)]);
        let protected = fixture.form("IF", &[c, exit, Word::fixnum(2)]);
        let unwind = fixture.form("UNWIND-PROTECT", &[protected, cleanup]);
        fixture.form("BLOCK", &[o, unwind])
    } else {
        fixture.form("UNWIND-PROTECT", &[Word::fixnum(1), cleanup])
    };
    let (_, form) = expand_build(&mut builder, &mut fixture, id, input, "cleanup handler")?;
    let lowered = ncl_hir::lower::lower(&form.verify(builder.symbols())?)?;
    ncl_ir::verify(&lowered.entry).map_err(|errors| format!("invalid MIR: {errors:?}"))?;
    let regions = &lowered.entry.handler_regions;
    assert!(regions.len() >= 3);
    let unique = regions
        .iter()
        .map(|region| region.id)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(unique.len(), regions.len());
    Ok(())
}
