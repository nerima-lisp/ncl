use super::*;
use ncl_hir::binding::BindingNamespace;
use ncl_hir::{ClTypeKind, OpaqueOperand};

#[test]
fn duplicate_parallel_let_names_report_a_variable_binding_error() -> TestResult<()> {
    let (id, mut builder, _) = context(126);
    let name = user_symbol("DUPLICATE");
    let expr = Expr::Let {
        sequential: false,
        bindings: vec![
            LetBinding {
                name: name.clone(),
                value: Some(nil()),
            },
            LetBinding {
                name,
                value: Some(truth()),
            },
        ],
        declarations: Vec::new(),
        body: vec![nil()],
    };
    let source = "(let ((duplicate nil) (duplicate t)) nil)";
    let (origins, origin) = source_origin(id, source)?;

    assert!(matches!(
        builder.build_form(id, &expr, origins, origin),
        Err(HirBuildError::Binding(
            ncl_hir::BindingError::DuplicateName { namespace, .. }
        )) if namespace == BindingNamespace::Variable
    ));
    Ok(())
}

#[test]
fn duplicate_local_function_names_report_a_function_binding_error() -> TestResult<()> {
    let (id, mut builder, _) = context(127);
    let definition = || LocalFunction {
        name: user_symbol("DUPLICATE"),
        lambda: plain_lambda(vec![nil()]),
    };
    let expr = Expr::Flet {
        definitions: vec![definition(), definition()],
        declarations: Vec::new(),
        body: vec![nil()],
    };
    let source = "(flet ((duplicate () nil) (duplicate () nil)) nil)";
    let (origins, origin) = source_origin(id, source)?;

    assert!(matches!(
        builder.build_form(id, &expr, origins, origin),
        Err(HirBuildError::Binding(
            ncl_hir::BindingError::DuplicateName { namespace, .. }
        )) if namespace == BindingNamespace::Function
    ));
    Ok(())
}

#[test]
fn macro_lambda_list_fields_and_patterns_report_the_unrepresentable_form() -> TestResult<()> {
    let (base, mut builder, _) = context(128);
    let pattern = || ParamName::Pattern(Box::new(LambdaList::new()));

    let mut whole = LambdaList::new();
    whole.whole = Some(user_symbol("WHOLE"));
    let mut environment = LambdaList::new();
    environment.environment = Some(user_symbol("ENVIRONMENT"));
    let mut body = LambdaList::new();
    body.body = Some(pattern());
    let mut required = LambdaList::new();
    required.required.push(pattern());
    let mut optional = LambdaList::new();
    optional.optional.push(OptionalParam {
        name: pattern(),
        default: None,
        supplied_p: None,
    });
    let mut optional_supplied_p = LambdaList::new();
    optional_supplied_p.optional.push(OptionalParam {
        name: ParamName::Symbol(user_symbol("VALUE")),
        default: None,
        supplied_p: Some(pattern()),
    });
    let mut key = LambdaList::new();
    key.keys.push(KeyParam {
        keyword: user_symbol("KEY"),
        name: pattern(),
        default: None,
        supplied_p: None,
    });
    let mut key_supplied_p = LambdaList::new();
    key_supplied_p.keys.push(KeyParam {
        keyword: user_symbol("KEY"),
        name: ParamName::Symbol(user_symbol("VALUE")),
        default: None,
        supplied_p: Some(pattern()),
    });
    let mut aux = LambdaList::new();
    aux.aux.push(AuxParam {
        name: pattern(),
        default: None,
    });
    let mut rest = LambdaList::new();
    rest.rest = Some(pattern());

    let cases = [
        (whole, "(lambda (&whole whole) nil)"),
        (environment, "(lambda (&environment environment) nil)"),
        (body, "(lambda (&body body) nil)"),
        (required, "(lambda ((x)) nil)"),
        (optional, "(lambda (&optional (x)) nil)"),
        (
            optional_supplied_p,
            "(lambda (&optional (value nil (supplied-p))) nil)",
        ),
        (key, "(lambda (&key ((:key (x)))) nil)"),
        (
            key_supplied_p,
            "(lambda (&key (:key value supplied-p)) nil)",
        ),
        (aux, "(lambda (&aux (x)) nil)"),
        (rest, "(lambda (&rest (x)) nil)"),
    ];
    for (index, (lambda_list, source)) in cases.into_iter().enumerate() {
        let id = FormId::new(base.compilation_unit(), u32::try_from(index)?);
        let expr = Expr::Lambda(Box::new(lambda(lambda_list, Vec::new(), vec![nil()])));
        build_error(
            &mut builder,
            id,
            &expr,
            source,
            HirBuildError::Unrepresentable(UnsupportedHirForm::LambdaPattern),
        )?;
    }
    Ok(())
}

#[test]
fn non_speed_optimization_qualities_reject_out_of_range_values() -> TestResult<()> {
    let (base, mut builder, _) = context(129);
    let cases = [
        (Quality::Space, "space"),
        (Quality::Safety, "safety"),
        (Quality::Debug, "debug"),
    ];

    // CLHS optimization qualities range from zero through three.
    // CLHS HyperSpec Body/d_optimi
    for (index, (quality, name)) in cases.into_iter().enumerate() {
        let id = FormId::new(base.compilation_unit(), u32::try_from(index)?);
        let expr = Expr::Locally {
            declarations: vec![Declaration::Optimize(vec![OptimizeQuality {
                quality,
                value: 4,
            }])],
            body: vec![nil()],
        };
        build_error(
            &mut builder,
            id,
            &expr,
            &format!("(locally (declare (optimize ({name} 4))) nil)"),
            HirBuildError::Policy(OptimizationQualityError::OutOfRange(4)),
        )?;
    }
    Ok(())
}

#[test]
fn unsupported_member_values_retain_the_source_type_opaque() -> TestResult<()> {
    let (id, mut builder, _) = context(130);
    let expr = the(compound_type("MEMBER", [Literal::String(vec!['x'])]));
    let form = build(&mut builder, id, &expr, "(the (member \"x\") 7)")?;
    let (asserted_type, source_constant) = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            NodeKind::TypeAssertion {
                asserted_type,
                expected_type,
                ..
            } => Some((*asserted_type, *expected_type)),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("THE did not retain its MEMBER type"))?;
    let Some(ClTypeKind::Opaque { operands, .. }) =
        form.types().get(asserted_type).map(ncl_hir::ClType::kind)
    else {
        return Err(std::io::Error::other("unsupported MEMBER value was not kept opaque").into());
    };

    // CLHS MEMBER type specifiers denote the listed objects; HIR retains unmodeled values as source constants.
    // CLHS HyperSpec Body/t_member
    assert_eq!(operands, &[OpaqueOperand::Constant(source_constant)]);
    let Some(ncl_hir::Literal::Cons(operator, arguments)) =
        form.type_spec_constant(source_constant)
    else {
        return Err(std::io::Error::other("MEMBER source type constant is missing").into());
    };
    let ncl_hir::Literal::Symbol(operator) = operator.as_ref() else {
        return Err(std::io::Error::other("MEMBER source type operator is missing").into());
    };
    assert!(
        builder
            .symbols()
            .get(*operator)
            .is_some_and(
                |symbol| symbol.package() == Some("COMMON-LISP") && symbol.name() == "MEMBER"
            )
    );
    let ncl_hir::Literal::Cons(member, tail) = arguments.as_ref() else {
        return Err(std::io::Error::other("MEMBER source value is missing").into());
    };
    assert!(matches!(
        member.as_ref(),
        ncl_hir::Literal::String(chars) if chars.as_slice() == ['x']
    ));
    assert!(matches!(tail.as_ref(), ncl_hir::Literal::Nil));
    Ok(())
}
