use super::*;

#[test]
fn build_form_reports_wrong_form_for_a_foreign_compilation_unit() -> TestResult<()> {
    let (_, mut builder, _) = context(121);
    let foreign_form = FormId::new(ncl_hir::CompilationUnitId::new(122), 0);
    let expr = Expr::Constant(Literal::T);
    let (origins, origin) = source_origin(foreign_form, "t")?;

    let result = builder.build_form(foreign_form, &expr, origins, origin);

    assert_eq!(
        result.err(),
        Some(HirBuildError::Verification(ncl_hir::VerifyError::WrongForm))
    );
    Ok(())
}

#[test]
fn build_form_reports_a_foreign_symbol_form() -> TestResult<()> {
    let (_, mut builder, _) = context(123);
    let foreign_form = FormId::new(ncl_hir::CompilationUnitId::new(124), 0);
    let expr = Expr::Constant(Literal::Symbol(user_symbol("FOREIGN")));
    let (origins, origin) = source_origin(foreign_form, "'foreign")?;

    let result = builder.build_form(foreign_form, &expr, origins, origin);

    assert_eq!(
        result.err(),
        Some(HirBuildError::Symbol(ncl_hir::SymbolError::ForeignForm(
            foreign_form
        )))
    );
    Ok(())
}

#[test]
fn build_form_reports_a_default_origin_missing_from_its_source_table() -> TestResult<()> {
    let (id, mut builder, _) = context(125);
    let (origins, _) = source_origin(id, "t")?;
    let missing = ncl_hir::SourceOriginId::try_from_index(id, 1)?;
    let expr = Expr::Constant(Literal::T);

    assert!(matches!(
        builder.build_form(id, &expr, origins, missing),
        Err(HirBuildError::Form(ncl_hir::FormError::InvalidOrigin(origin))) if origin == missing
    ));
    Ok(())
}
