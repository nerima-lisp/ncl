use ncl_compiler_front::hir_builder::{HirBuildError, HirBuilder, UnsupportedHirForm};
use ncl_compiler_front::{
    AuxParam, Declaration, EvalSituation, Expr, FunctionDesignator, KeyParam, LambdaExpr,
    LambdaList, LetBinding, Literal, LocalFunction, NumberLiteral as FrontNumber, Operator,
    OptimizeQuality, OptionalParam, ParamName, Quality, SymbolRef, TagbodyItem, TypeSpecifier,
};
use ncl_hir::{
    ClTypeKind, ExitTarget, FormId, HirDeclaration, MemberValue, NodeKind,
    OptimizationQualityError, VariableTarget,
};
use ncl_object::Word;

use super::common::{TestResult, build, context, source_origin};

fn cl_symbol(name: &str) -> SymbolRef {
    SymbolRef::interned("COMMON-LISP", name)
}

fn user_symbol(name: &str) -> SymbolRef {
    SymbolRef::interned("COMMON-LISP-USER", name)
}

const fn nil() -> Expr {
    Expr::Constant(Literal::Nil)
}

const fn truth() -> Expr {
    Expr::Constant(Literal::T)
}

fn literal_symbol(name: &str) -> Literal {
    Literal::Symbol(cl_symbol(name))
}

fn literal_list(items: impl IntoIterator<Item = Literal>) -> Literal {
    items
        .into_iter()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .fold(Literal::Nil, |tail, head| {
            Literal::Cons(Box::new(head), Box::new(tail))
        })
}

fn compound_type(name: &str, operands: impl IntoIterator<Item = Literal>) -> Literal {
    literal_list(std::iter::once(literal_symbol(name)).chain(operands))
}

fn the(specifier: Literal) -> Expr {
    Expr::The {
        type_specifier: TypeSpecifier::new(specifier),
        value: Box::new(Expr::Constant(Literal::fixnum(7))),
    }
}

const fn lambda(
    lambda_list: LambdaList,
    declarations: Vec<Declaration>,
    body: Vec<Expr>,
) -> LambdaExpr {
    LambdaExpr {
        lambda_list,
        declarations,
        docstring: None,
        body,
    }
}

const fn plain_lambda(body: Vec<Expr>) -> LambdaExpr {
    lambda(LambdaList::new(), Vec::new(), body)
}

fn local_function(body: Vec<Expr>, declarations: Vec<Declaration>) -> LocalFunction {
    LocalFunction {
        name: user_symbol("LOCAL"),
        lambda: lambda(LambdaList::new(), declarations, body),
    }
}

fn local_forms(
    recursive: bool,
    definition: LocalFunction,
    declarations: Vec<Declaration>,
    body: Vec<Expr>,
) -> Expr {
    if recursive {
        Expr::Labels {
            definitions: vec![definition],
            declarations,
            body,
        }
    } else {
        Expr::Flet {
            definitions: vec![definition],
            declarations,
            body,
        }
    }
}

fn bad_type_declaration() -> Declaration {
    Declaration::Type {
        type_specifier: TypeSpecifier::new(Literal::fixnum(9)),
        names: vec![user_symbol("X")],
    }
}

fn unsupported_macrolet(fixture: &mut crate::forms::Fixture) -> TestResult<Expr> {
    let name = fixture.user("M");
    let lambda_list = fixture.list(&[]);
    let definition = fixture.list(&[name, lambda_list, Word::NIL]);
    let definitions = fixture.list(&[definition]);
    let input = fixture.form("MACROLET", &[definitions, Word::NIL]);
    Ok(fixture.expand(input)?)
}

fn child_error(source: &str, expr: Expr) -> (String, Expr, HirBuildError) {
    (
        source.to_owned(),
        expr,
        HirBuildError::Unrepresentable(UnsupportedHirForm::Macrolet),
    )
}

fn typed_error(source: &str, expr: Expr, error: HirBuildError) -> (String, Expr, HirBuildError) {
    (source.to_owned(), expr, error)
}

fn build_error(
    builder: &mut HirBuilder,
    id: FormId,
    expr: &Expr,
    source: &str,
    expected: HirBuildError,
) -> TestResult<()> {
    let (origins, origin) = source_origin(id, source)?;
    let result = builder.build_form(id, expr, origins, origin);
    assert!(
        matches!(&result, Err(actual) if *actual == expected),
        "unexpected source build result for {source}: {result:?}"
    );
    Ok(())
}

#[path = "source_results/api_boundary.rs"]
mod api_boundary;
#[path = "source_results/coverage_contracts.rs"]
mod coverage_contracts;
#[path = "source_results/declarations.rs"]
mod declarations;
mod nonlocal_tags;
#[path = "source_results/parent_errors.rs"]
mod parent_errors;

#[test]
fn special_declaration_marks_the_sequential_binding_and_scope_metadata() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(112);
    let name = user_symbol("X");
    let expr = Expr::Let {
        sequential: true,
        bindings: vec![LetBinding {
            name: name.clone(),
            value: Some(Expr::Constant(Literal::fixnum(3))),
        }],
        declarations: vec![Declaration::Special(vec![name])],
        body: vec![Expr::Variable(user_symbol("X"))],
    };
    let form = build(
        &mut builder,
        id,
        &expr,
        "(let* ((x 3)) (declare (special x)) x)",
    )?;
    let root = form
        .roots()
        .first()
        .and_then(|root| form.nodes().get(*root))
        .ok_or_else(|| std::io::Error::other("LET* root is missing"))?;
    let NodeKind::Let {
        body_scope, body, ..
    } = &root.kind
    else {
        return Err(std::io::Error::other("source LET* did not build a LET node").into());
    };
    let body_node = body
        .first()
        .and_then(|body| form.nodes().get(*body))
        .ok_or_else(|| std::io::Error::other("declared variable read is missing"))?;
    let metadata = form
        .scope_metadata()
        .get(body_scope)
        .ok_or_else(|| std::io::Error::other("LET* body metadata is missing"))?;
    let special_id = match metadata.declarations.as_slice() {
        [HirDeclaration::Special { names }] if names.len() == 1 => names[0],
        _ => return Err(std::io::Error::other("SPECIAL declaration metadata is missing").into()),
    };
    // CLHS SPECIAL declarations make a declared binding special.
    // CLHS HyperSpec Body/d_specia
    assert_eq!(
        body_node.kind,
        ncl_hir::NodeKind::VariableReference {
            target: VariableTarget::Special(special_id)
        }
    );
    assert_eq!(
        builder
            .symbols()
            .get(special_id)
            .map(ncl_hir::HirSymbol::name),
        Some("X")
    );
    Ok(())
}

#[test]
fn invalid_optimization_quality_is_a_typed_policy_error() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(114);
    let expr = Expr::Locally {
        declarations: vec![Declaration::Optimize(vec![OptimizeQuality {
            quality: Quality::Speed,
            value: 4,
        }])],
        body: vec![nil()],
    };
    // CLHS optimization qualities range from zero through three.
    // CLHS HyperSpec Body/d_optimi
    build_error(
        &mut builder,
        id,
        &expr,
        "(locally (declare (optimize (speed 4))) nil)",
        HirBuildError::Policy(OptimizationQualityError::OutOfRange(4)),
    )
}

#[test]
fn complex_literal_preserves_both_component_kinds_and_values() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(115);
    let expr = Expr::Constant(Literal::Number(FrontNumber::Complex {
        real: Box::new(FrontNumber::Fixnum(5)),
        imaginary: Box::new(FrontNumber::SingleFloat(0.25)),
    }));
    let form = build(&mut builder, id, &expr, "#C(5 0.25)")?;
    let actual = form.nodes().iter().find_map(|(_, node)| match &node.kind {
        ncl_hir::NodeKind::Literal(literal) => Some(literal),
        _ => None,
    });
    // CLHS #C syntax contains two real numeric components.
    // CLHS HyperSpec Body/02_ca
    assert!(
        matches!(actual, Some(ncl_hir::Literal::Number(ncl_hir::NumberLiteral::Complex { real, imaginary }))
            if matches!(real.as_ref(), ncl_hir::NumberLiteral::Fixnum(5))
                && matches!(imaginary.as_ref(), ncl_hir::NumberLiteral::SingleFloat(bits) if *bits == 0.25_f32.to_bits())
        )
    );
    Ok(())
}

#[test]
fn member_type_maps_cl_nil_and_t_symbols_to_member_values() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(116);
    let expr = the(compound_type(
        "MEMBER",
        [literal_symbol("NIL"), literal_symbol("T")],
    ));
    let form = build(&mut builder, id, &expr, "(the (member nil t) 7)")?;
    let type_id = form.nodes().iter().find_map(|(_, node)| match &node.kind {
        ncl_hir::NodeKind::TypeAssertion { asserted_type, .. } => Some(*asserted_type),
        _ => None,
    });
    let kind = type_id.and_then(|id| form.types().get(id).map(ncl_hir::ClType::kind));
    // CLHS MEMBER types denote a finite set of eql values.
    // CLHS HyperSpec Body/t_member
    assert_eq!(
        kind,
        Some(&ClTypeKind::Member(vec![
            MemberValue::Nil,
            MemberValue::True
        ]))
    );
    Ok(())
}

#[test]
fn invalid_type_specifiers_propagate_through_recursive_conversions() -> TestResult<()> {
    let (base, mut builder, _fixture) = context(117);
    let error = HirBuildError::Unrepresentable(UnsupportedHirForm::TypeSpecifier);
    let invalid = Literal::fixnum(9);
    let cases = [
        ("(the 9 7)", invalid.clone()),
        ("(the nil 7)", Literal::Nil),
        (
            "(the (or integer 9) 7)",
            compound_type("OR", [literal_symbol("INTEGER"), invalid.clone()]),
        ),
        (
            "(the (and integer 9) 7)",
            compound_type("AND", [literal_symbol("INTEGER"), invalid.clone()]),
        ),
        ("(the (not 9) 7)", compound_type("NOT", [invalid.clone()])),
        ("(the (cons 9) 7)", compound_type("CONS", [invalid])),
    ];
    for (index, (source, specifier)) in cases.iter().enumerate() {
        build_error(
            &mut builder,
            FormId::new(base.compilation_unit(), u32::try_from(index)?),
            &the(specifier.clone()),
            source,
            error,
        )?;
    }
    Ok(())
}

#[test]
fn lexical_tagbody_go_inside_a_lambda_preserves_the_non_local_exit() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(118);
    let flag = fixture.user("FLAG");
    let out = fixture.user("OUT");
    let n = fixture.user("N");
    let go = fixture.form("GO", &[out]);
    let lambda_list = fixture.list(&[]);
    let lambda = fixture.form("LAMBDA", &[lambda_list, go]);
    let function = fixture.form("FUNCTION", &[lambda]);
    let call = fixture.form("F2", &[flag, function]);
    let setq = fixture.form("SETQ", &[n, call]);
    let print = fixture.form("PRIN1", &[n]);
    let tagbody = fixture.form("TAGBODY", &[setq, out, print]);
    let binding = fixture.list(&[n, Word::fixnum(1)]);
    let bindings = fixture.list(&[binding]);
    let input = fixture.form("LET", &[bindings, tagbody]);
    let expr = fixture.expand(input)?;
    let source = "(let ((n 1)) (tagbody (setq n (f2 flag #'(lambda () (go out)))) out (prin1 n)))";
    let (origins, origin) = source_origin(id, source)?;
    // The CLHS TAGBODY example closes over OUT, then invokes the closure while
    // the TAGBODY is active, so the HIR exit must retain that lexical target.
    // CLHS HyperSpec Body/s_tagbod
    let form = builder.build_form(id, &expr, origins, origin)?;
    let target = form
        .nodes()
        .iter()
        .find_map(|(_, node)| match &node.kind {
            ncl_hir::NodeKind::NonLocalExit {
                target: ExitTarget::Tag(target),
                ..
            } => Some(*target),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("lambda GO did not become a non-local Tag exit"))?;
    assert!(form.nodes().iter().any(|(_, node)| matches!(&node.kind,
        ncl_hir::NodeKind::Tagbody { tags, .. }
            if tags.iter().any(|tag| tag.block == target
                && builder.symbols().get(tag.name).is_some_and(|symbol| symbol.name() == "OUT"))
    )));
    Ok(())
}
