use ncl_compiler_front::{Declaration, Expr, OptimizeQuality, Quality, TypeSpecifier};
use ncl_hir::{
    BuiltinType, ClTypeKind, HirDeclaration, HirForm, HirQuality, NodeKind, ScopeMetadata,
};

use super::{TestResult, build, compound_type, context, literal_symbol, the, user_symbol};

#[test]
fn declarations_preserve_source_types_and_optimization_policy() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(113);
    let integer = literal_symbol("INTEGER");
    let function_type = compound_type("FUNCTION", [literal_symbol("*"), literal_symbol("T")]);
    let expr = Expr::Locally {
        declarations: vec![
            Declaration::Type {
                type_specifier: TypeSpecifier::new(integer.clone()),
                names: vec![user_symbol("X")],
            },
            Declaration::Ftype {
                type_specifier: TypeSpecifier::new(function_type),
                name: user_symbol("CALLBACK"),
            },
            Declaration::Optimize(vec![
                OptimizeQuality {
                    quality: Quality::Speed,
                    value: 2,
                },
                OptimizeQuality {
                    quality: Quality::Space,
                    value: 1,
                },
                OptimizeQuality {
                    quality: Quality::Safety,
                    value: 3,
                },
                OptimizeQuality {
                    quality: Quality::Debug,
                    value: 0,
                },
                OptimizeQuality {
                    quality: Quality::CompilationSpeed,
                    value: 1,
                },
            ]),
        ],
        body: vec![the(integer)],
    };
    let source = "(locally (declare (type integer x) (ftype (function * t) callback) (optimize (speed 2) (space 1) (safety 3) (debug 0) (compilation-speed 1))) (the integer 7))";
    let form = build(&mut builder, id, &expr, source)?;
    let root = form
        .roots()
        .first()
        .and_then(|root| form.nodes().get(*root))
        .ok_or_else(|| std::io::Error::other("LOCALLY root is missing"))?;
    let NodeKind::Sequence { body_scope, .. } = &root.kind else {
        return Err(std::io::Error::other("LOCALLY did not build a sequence").into());
    };
    let metadata = form
        .scope_metadata()
        .get(body_scope)
        .ok_or_else(|| std::io::Error::other("LOCALLY declaration metadata is missing"))?;

    assert_variable_type(&form, metadata)?;
    assert_function_type(&form, metadata);
    assert_optimization_policy(metadata);
    Ok(())
}

fn assert_variable_type(form: &HirForm, metadata: &ScopeMetadata) -> TestResult<()> {
    let type_id = metadata
        .declarations
        .iter()
        .find_map(|declaration| match declaration {
            HirDeclaration::Type {
                type_id,
                source_specifier,
                names,
            } if names.len() == 1
                && matches!(
                    form.type_spec_constant(*source_specifier),
                    Some(ncl_hir::Literal::Symbol(_))
                ) =>
            {
                Some(*type_id)
            }
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("TYPE declaration did not retain its source type"))?;
    assert_eq!(
        form.types().get(type_id).map(ncl_hir::ClType::kind),
        Some(&ClTypeKind::Named(BuiltinType::Integer))
    );
    Ok(())
}

fn assert_function_type(form: &HirForm, metadata: &ScopeMetadata) {
    assert!(metadata.declarations.iter().any(|declaration| matches!(declaration,
        HirDeclaration::Ftype { type_id, source_specifier, .. }
            if matches!(form.types().get(*type_id).map(ncl_hir::ClType::kind), Some(ClTypeKind::Opaque { .. }))
                && matches!(form.type_spec_constant(*source_specifier), Some(ncl_hir::Literal::Cons(_, _)))
    )));
}

fn assert_optimization_policy(metadata: &ScopeMetadata) {
    let settings = metadata
        .declarations
        .iter()
        .find_map(|declaration| match declaration {
            HirDeclaration::Optimize { settings } => Some(
                settings
                    .iter()
                    .map(|setting| (setting.quality, setting.value))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        });
    assert_eq!(
        settings,
        Some(vec![
            (HirQuality::Speed, 2),
            (HirQuality::Space, 1),
            (HirQuality::Safety, 3),
            (HirQuality::Debug, 0),
            (HirQuality::CompilationSpeed, 1),
        ])
    );
    assert_eq!(
        (
            metadata.policy.speed().value(),
            metadata.policy.space().value(),
            metadata.policy.safety().value(),
            metadata.policy.debug().value()
        ),
        (2, 1, 3, 0)
    );
}
