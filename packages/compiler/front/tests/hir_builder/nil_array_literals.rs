use ncl_compiler_front::{Expr, Literal as FrontLiteral, NumberLiteral as FrontNumber};
use ncl_ir::{
    ArrayElementType as IrArrayElementType, Constant, Function, SpecializedArrayElementType,
    StructureKind,
};
use ncl_object::ArrayElementType;

use super::common::{TestResult, build, context, lower_both_and_verify};

fn literal_kind(function: &Function, identity: u32) -> Option<&StructureKind> {
    let value = function
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::LiteralObject {
                identity: actual,
                value,
            } if *actual == identity => Some(*value),
            _ => None,
        })?;
    match function.constants.get(usize::try_from(value.0).ok()?)? {
        Constant::Structure { kind, .. } => Some(kind),
        _ => None,
    }
}

#[test]
fn arrays_of_nil_keep_their_element_type_in_both_compilers() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(162);
    let expr = Expr::Progn(vec![
        Expr::Constant(FrontLiteral::SpecializedArray {
            identity: 80,
            element_type: ArrayElementType::Nil,
            elements: vec![FrontLiteral::Character(0); 3],
        }),
        Expr::Constant(FrontLiteral::Array {
            identity: 81,
            dimensions: vec![2, 0],
            element_type: ArrayElementType::Nil,
            elements: Vec::new(),
        }),
    ]);
    let form = build(&mut builder, id, &expr, "literal arrays of nil")?;
    let (hir, baseline) = lower_both_and_verify(&builder, &form, &expr)?;
    for function in [&hir.entry, &baseline.entry] {
        assert_eq!(
            literal_kind(function, 80),
            Some(&StructureKind::SpecializedArray {
                element_type: SpecializedArrayElementType::Nil,
            })
        );
        assert_eq!(
            literal_kind(function, 81),
            Some(&StructureKind::Array {
                dimensions: vec![2, 0],
                element_type: IrArrayElementType::Nil,
            })
        );
    }
    Ok(())
}

#[test]
fn numbers_inside_a_list_keep_their_parts_in_both_compilers() -> TestResult<()> {
    let (id, mut builder, _fixture) = context(163);
    let complex = FrontNumber::Complex {
        real: Box::new(FrontNumber::Fixnum(3)),
        imaginary: Box::new(FrontNumber::Fixnum(4)),
    };
    let expr = Expr::Progn(vec![
        Expr::Constant(FrontLiteral::Number(FrontNumber::SingleFloat(1.5))),
        Expr::Constant(FrontLiteral::list(
            vec![
                FrontLiteral::Number(complex),
                FrontLiteral::Number(FrontNumber::SingleFloat(2.5)),
            ],
            FrontLiteral::Nil,
        )),
    ]);
    let form = build(&mut builder, id, &expr, "numbers in a literal list")?;
    let (hir, baseline) = lower_both_and_verify(&builder, &form, &expr)?;
    for function in [&hir.entry, &baseline.entry] {
        let parts = function
            .constants
            .iter()
            .find_map(|constant| match constant {
                Constant::Complex { real, imaginary } => Some([*real, *imaginary]),
                _ => None,
            })
            .ok_or_else(|| std::io::Error::other("complex constant is missing"))?;
        for (part, expected) in parts.into_iter().zip([3, 4]) {
            assert_eq!(
                function.constants.get(usize::try_from(part.0)?),
                Some(&Constant::Fixnum(expected))
            );
        }
        for value in [1.5, 2.5] {
            assert!(function.constants.contains(&Constant::SingleFloat(value)));
        }
    }
    Ok(())
}
