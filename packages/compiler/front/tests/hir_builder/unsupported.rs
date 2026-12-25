use crate::forms::Fixture;
use ncl_compiler_front::hir_builder::{HirBuildError, HirBuilder, UnsupportedHirForm};
use ncl_compiler_front::{
    Declaration, Expr, GoTag, LetBinding, Literal, Operator, OptimizeQuality, Quality, SymbolRef,
    TagbodyItem, TypeSpecifier,
};
use ncl_hir::{CompilationUnitId, FormId};

use super::common::{TestResult, fixture_text, source_origin};

#[test]
fn special_let_bindings_are_rejected_until_dynamic_binding_is_supported() -> TestResult<()> {
    let name = SymbolRef::interned("COMMON-LISP-USER", "*X*");
    for sequential in [false, true] {
        let id = FormId::new(CompilationUnitId::new(216), 0);
        let mut builder = HirBuilder::new(id.compilation_unit());
        let expr = Expr::Let {
            sequential,
            bindings: vec![LetBinding {
                name: name.clone(),
                value: Some(Expr::Constant(Literal::Nil)),
            }],
            declarations: vec![Declaration::Special(vec![name.clone()])],
            body: vec![Expr::Variable(name.clone())],
        };
        let (origins, origin) = source_origin(id, "special binding")?;
        assert!(matches!(
            builder.build_form(id, &expr, origins, origin),
            Err(HirBuildError::Unrepresentable(
                UnsupportedHirForm::SpecialBinding
            ))
        ));
    }
    Ok(())
}

#[test]
fn retained_local_macro_definitions_and_unknown_quality_fail_typed() -> TestResult<()> {
    let unit = CompilationUnitId::new(41);
    let mut builder = HirBuilder::new(unit);
    let mut fixture = Fixture::new();
    let name = fixture.user("M");
    let parameter = fixture.user("X");
    let lambda_list = fixture.list(&[parameter]);
    let quoted_body = fixture.form("QUOTE", &[parameter]);
    let definition = fixture.list(&[name, lambda_list, quoted_body]);
    let definitions = fixture.list(&[definition]);
    let macrolet = fixture.form("MACROLET", &[definitions]);
    let expr = fixture.expand(macrolet)?;
    let source = fixture_text(
        include_str!("../fixtures/hir-bridge/unsupported.lisp"),
        "(macrolet ((m (x) (quote x)))\n  (m 1))\n(symbol-macrolet ((x y))\n  x)\n",
    );
    let id = FormId::new(unit, 0);
    let (origins, origin) = source_origin(id, source)?;
    assert!(matches!(
        builder.build_form(id, &expr, origins, origin),
        Err(HirBuildError::Unrepresentable(UnsupportedHirForm::Macrolet))
    ));

    let name = fixture.user("X");
    let expansion = fixture.user("Y");
    let definition = fixture.list(&[name, expansion]);
    let definitions = fixture.list(&[definition]);
    let body = fixture.user("X");
    let symbol_macrolet = fixture.form("SYMBOL-MACROLET", &[definitions, body]);
    let expr = fixture.expand(symbol_macrolet)?;
    let id = FormId::new(unit, 1);
    let (origins, origin) = source_origin(id, source)?;
    assert!(matches!(
        builder.build_form(id, &expr, origins, origin),
        Err(HirBuildError::Unrepresentable(
            UnsupportedHirForm::SymbolMacrolet
        ))
    ));

    let id = FormId::new(unit, 2);
    let expr = Expr::Locally {
        declarations: vec![Declaration::Optimize(vec![OptimizeQuality {
            quality: Quality::Unknown,
            value: 1,
        }])],
        body: vec![Expr::Constant(Literal::Nil)],
    };
    let (origins, origin) = source_origin(id, "(locally (declare (optimize (unknown 1))) nil)")?;
    assert!(matches!(
        builder.build_form(id, &expr, origins, origin),
        Err(HirBuildError::Unrepresentable(
            UnsupportedHirForm::UnknownOptimizationQuality
        ))
    ));
    Ok(())
}

#[test]
fn nested_unknown_go_errors_propagate_through_enclosing_forms() -> TestResult<()> {
    let tag = SymbolRef::interned("COMMON-LISP-USER", "MISSING");
    let name = SymbolRef::interned("COMMON-LISP-USER", "X");
    let invalid = Expr::Go {
        tag: GoTag::Symbol(tag),
    };
    let nil = Expr::Constant(Literal::Nil);
    let cases = [
        (
            "block",
            Expr::Block {
                name: name.clone(),
                body: vec![invalid.clone()],
            },
        ),
        (
            "return",
            Expr::Block {
                name: name.clone(),
                body: vec![Expr::ReturnFrom {
                    name: name.clone(),
                    value: Some(Box::new(invalid.clone())),
                }],
            },
        ),
        (
            "tagbody",
            Expr::Tagbody(vec![TagbodyItem::Form(invalid.clone())]),
        ),
        (
            "catch-tag",
            Expr::Catch {
                tag: Box::new(invalid.clone()),
                body: vec![],
            },
        ),
        (
            "catch-body",
            Expr::Catch {
                tag: Box::new(nil.clone()),
                body: vec![invalid.clone()],
            },
        ),
        (
            "throw-value",
            Expr::Throw {
                tag: Box::new(nil.clone()),
                value: Box::new(invalid.clone()),
            },
        ),
        (
            "cleanup",
            Expr::UnwindProtect {
                protected: Box::new(nil),
                cleanup: vec![invalid.clone()],
            },
        ),
        (
            "let-init",
            Expr::Let {
                sequential: false,
                bindings: vec![LetBinding {
                    name: name.clone(),
                    value: Some(invalid.clone()),
                }],
                declarations: vec![],
                body: vec![],
            },
        ),
        (
            "let-body",
            Expr::Let {
                sequential: true,
                bindings: vec![],
                declarations: vec![],
                body: vec![invalid.clone()],
            },
        ),
        ("setq", Expr::Setq(vec![(name.clone(), invalid.clone())])),
        (
            "call",
            Expr::Call {
                operator: Operator::Name(name),
                arguments: vec![invalid],
            },
        ),
    ];
    assert_unknown_tag_errors(cases)
}

#[test]
fn nested_unknown_go_errors_propagate_through_value_forms() -> TestResult<()> {
    let invalid = Expr::Go {
        tag: GoTag::Symbol(SymbolRef::interned("COMMON-LISP-USER", "MISSING")),
    };
    let nil = Expr::Constant(Literal::Nil);
    let cases = [
        (
            "if-then",
            Expr::If {
                test: Box::new(nil.clone()),
                then: Box::new(invalid.clone()),
                otherwise: None,
            },
        ),
        (
            "if-else",
            Expr::If {
                test: Box::new(nil.clone()),
                then: Box::new(nil.clone()),
                otherwise: Some(Box::new(invalid.clone())),
            },
        ),
        (
            "mv-call",
            Expr::MultipleValueCall {
                function: Box::new(nil.clone()),
                arguments: vec![invalid.clone()],
            },
        ),
        (
            "mv-prog1",
            Expr::MultipleValueProg1 {
                first: Box::new(nil),
                forms: vec![invalid.clone()],
            },
        ),
        (
            "the",
            Expr::The {
                type_specifier: TypeSpecifier::new(Literal::T),
                value: Box::new(invalid.clone()),
            },
        ),
        (
            "locally",
            Expr::Locally {
                declarations: vec![],
                body: vec![invalid.clone()],
            },
        ),
        (
            "eval-when",
            Expr::EvalWhen {
                situations: vec![],
                body: vec![invalid.clone()],
            },
        ),
        (
            "load-time-value",
            Expr::LoadTimeValue {
                form: Box::new(invalid),
                read_only: true,
            },
        ),
    ];
    assert_unknown_tag_errors(cases)
}

fn assert_unknown_tag_errors(
    cases: impl IntoIterator<Item = (&'static str, Expr)>,
) -> TestResult<()> {
    for (label, expr) in cases {
        let id = FormId::new(CompilationUnitId::new(210), 0);
        let mut builder = HirBuilder::new(id.compilation_unit());
        let (origins, origin) = source_origin(id, label)?;
        assert!(
            matches!(
                builder.build_form(id, &expr, origins, origin),
                Err(HirBuildError::Unrepresentable(
                    UnsupportedHirForm::UnknownTag
                ))
            ),
            "{label} did not propagate the unknown tag"
        );
    }
    Ok(())
}

#[test]
fn invalid_symbol_identity_is_rejected_in_binding_and_control_positions() -> TestResult<()> {
    let invalid = SymbolRef {
        package: None,
        name: "BAD".to_owned(),
        uninterned: None,
    };
    let nil = Expr::Constant(Literal::Nil);
    let cases = [
        ("variable", Expr::Variable(invalid.clone())),
        (
            "block",
            Expr::Block {
                name: invalid.clone(),
                body: vec![],
            },
        ),
        (
            "return-from",
            Expr::ReturnFrom {
                name: invalid.clone(),
                value: None,
            },
        ),
        (
            "tag",
            Expr::Tagbody(vec![TagbodyItem::Tag(GoTag::Symbol(invalid.clone()))]),
        ),
        (
            "go",
            Expr::Go {
                tag: GoTag::Symbol(invalid.clone()),
            },
        ),
        (
            "let",
            Expr::Let {
                sequential: false,
                bindings: vec![LetBinding {
                    name: invalid.clone(),
                    value: None,
                }],
                declarations: vec![],
                body: vec![],
            },
        ),
        (
            "let-star",
            Expr::Let {
                sequential: true,
                bindings: vec![LetBinding {
                    name: invalid.clone(),
                    value: None,
                }],
                declarations: vec![],
                body: vec![],
            },
        ),
        ("setq", Expr::Setq(vec![(invalid.clone(), nil.clone())])),
        (
            "call",
            Expr::Call {
                operator: Operator::Name(invalid.clone()),
                arguments: vec![],
            },
        ),
        (
            "type",
            Expr::The {
                type_specifier: TypeSpecifier::new(Literal::Symbol(invalid.clone())),
                value: Box::new(nil),
            },
        ),
        (
            "special",
            Expr::Locally {
                declarations: vec![Declaration::Special(vec![invalid.clone()])],
                body: vec![],
            },
        ),
        (
            "inline",
            Expr::Locally {
                declarations: vec![Declaration::Inline(vec![invalid])],
                body: vec![],
            },
        ),
    ];
    assert_invalid_symbol_errors(cases)
}

fn assert_invalid_symbol_errors(
    cases: impl IntoIterator<Item = (&'static str, Expr)>,
) -> TestResult<()> {
    for (label, expr) in cases {
        let id = FormId::new(CompilationUnitId::new(211), 0);
        let mut builder = HirBuilder::new(id.compilation_unit());
        let (origins, origin) = source_origin(id, label)?;
        assert!(
            matches!(
                builder.build_form(id, &expr, origins, origin),
                Err(HirBuildError::Symbol(
                    ncl_hir::SymbolError::InvalidIdentityShape
                ))
            ),
            "{label} accepted an invalid symbol identity"
        );
    }
    Ok(())
}

#[test]
fn declarations_reject_invalid_symbol_identities_and_quality_values() -> TestResult<()> {
    let invalid = SymbolRef {
        package: None,
        name: "BAD".to_owned(),
        uninterned: None,
    };
    let valid_type = TypeSpecifier::new(Literal::Symbol(SymbolRef::interned(
        "COMMON-LISP",
        "INTEGER",
    )));
    let declarations = [
        Declaration::Type {
            type_specifier: valid_type.clone(),
            names: vec![invalid.clone()],
        },
        Declaration::Ftype {
            type_specifier: valid_type,
            name: invalid.clone(),
        },
        Declaration::Notinline(vec![invalid.clone()]),
        Declaration::DynamicExtent(vec![invalid.clone()]),
        Declaration::Ignore(vec![invalid.clone()]),
        Declaration::Ignorable(vec![invalid.clone()]),
        Declaration::Unknown {
            name: invalid.clone(),
            arguments: vec![],
        },
        Declaration::Unknown {
            name: SymbolRef::interned("COMMON-LISP-USER", "DECL"),
            arguments: vec![Literal::Symbol(invalid)],
        },
    ];
    let id = FormId::new(CompilationUnitId::new(212), 0);
    for (index, declaration) in declarations.into_iter().enumerate() {
        let mut builder = HirBuilder::new(id.compilation_unit());
        let expr = Expr::Locally {
            declarations: vec![declaration],
            body: vec![],
        };
        let (origins, origin) = source_origin(id, "invalid declaration")?;
        let result = builder.build_form(id, &expr, origins, origin);
        assert!(
            matches!(
                result,
                Err(HirBuildError::Symbol(
                    ncl_hir::SymbolError::InvalidIdentityShape
                ))
            ),
            "declaration {index}: {result:?}"
        );
    }
    for quality in [
        Quality::Speed,
        Quality::Space,
        Quality::Safety,
        Quality::Debug,
    ] {
        let mut builder = HirBuilder::new(id.compilation_unit());
        let expr = Expr::Locally {
            declarations: vec![Declaration::Optimize(vec![OptimizeQuality {
                quality,
                value: 4,
            }])],
            body: vec![],
        };
        let (origins, origin) = source_origin(id, "invalid quality")?;
        assert!(matches!(
            builder.build_form(id, &expr, origins, origin),
            Err(HirBuildError::Policy(
                ncl_hir::OptimizationQualityError::OutOfRange(4)
            ))
        ));
    }
    Ok(())
}

#[test]
fn composite_literals_reject_invalid_nested_symbol_identities() -> TestResult<()> {
    let invalid = Literal::Symbol(SymbolRef {
        package: None,
        name: "BAD".to_owned(),
        uninterned: None,
    });
    let literals = [
        Literal::Cons(Box::new(invalid.clone()), Box::new(Literal::Nil)),
        Literal::Cons(Box::new(Literal::Nil), Box::new(invalid.clone())),
        Literal::Vector(vec![Literal::Nil, invalid.clone()]),
        Literal::Array {
            identity: 1,
            dimensions: vec![1],
            element_type: ncl_object::ArrayElementType::T,
            elements: vec![invalid.clone()],
        },
        Literal::SpecializedArray {
            identity: 2,
            element_type: ncl_object::ArrayElementType::T,
            elements: vec![invalid],
        },
    ];
    for literal in literals {
        let id = FormId::new(CompilationUnitId::new(214), 0);
        let mut builder = HirBuilder::new(id.compilation_unit());
        let (origins, origin) = source_origin(id, "invalid nested symbol")?;
        assert!(matches!(
            builder.build_form(id, &Expr::Constant(literal), origins, origin),
            Err(HirBuildError::Symbol(
                ncl_hir::SymbolError::InvalidIdentityShape
            ))
        ));
    }
    Ok(())
}

#[test]
fn a_held_object_literal_is_rejected_as_unrepresentable() -> TestResult<()> {
    let id = FormId::new(CompilationUnitId::new(217), 0);
    let mut builder = HirBuilder::new(id.compilation_unit());
    let expr = Expr::Constant(Literal::Object { identity: 1 });
    let (origins, origin) = source_origin(id, "held object")?;
    assert!(matches!(
        builder.build_form(id, &expr, origins, origin),
        Err(HirBuildError::Unrepresentable(
            UnsupportedHirForm::HeldObject
        ))
    ));
    Ok(())
}
