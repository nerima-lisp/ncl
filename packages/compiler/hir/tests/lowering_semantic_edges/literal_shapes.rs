use super::*;

fn literal_form() -> TestResult<(ncl_hir::HirForm, SymbolTable)> {
    let (_, mut builder, symbols) = context(3, "2/3 #C(2 5) #(11 13)")?;
    let scope = builder.root_scope();
    let ratio = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Ratio {
            numerator: Box::new(NumberLiteral::Fixnum(2)),
            denominator: Box::new(NumberLiteral::Fixnum(3)),
        }),
    )?;
    let complex = literal(
        &mut builder,
        scope,
        Literal::Number(NumberLiteral::Complex {
            real: Box::new(NumberLiteral::Fixnum(2)),
            imaginary: Box::new(NumberLiteral::Fixnum(5)),
        }),
    )?;
    let array = literal(
        &mut builder,
        scope,
        Literal::Array {
            identity: 41,
            dimensions: vec![2],
            element_type: LiteralElementType::Fixnum,
            elements: vec![
                Literal::Number(NumberLiteral::Fixnum(11)),
                Literal::Number(NumberLiteral::Fixnum(13)),
            ],
        },
    )?;
    let specialized = literal(
        &mut builder,
        scope,
        Literal::SpecializedArray {
            identity: 42,
            element_type: LiteralElementType::Character,
            elements: vec![Literal::Character(65), Literal::Character(66)],
        },
    )?;
    builder.add_root(ratio)?;
    builder.add_root(complex)?;
    builder.add_root(array)?;
    builder.add_root(specialized)?;
    Ok((builder.finish()?, symbols))
}

fn assert_ratio_and_complex_constants(function: &Function) -> TestResult<()> {
    let ratio_parts = function
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::Ratio {
                numerator,
                denominator,
            } => Some((*numerator, *denominator)),
            _ => None,
        });
    let (numerator, denominator) =
        ratio_parts.ok_or_else(|| std::io::Error::other("ratio constant is missing"))?;
    assert_eq!(constant_at(function, numerator), Some(&Constant::Fixnum(2)));
    assert_eq!(
        constant_at(function, denominator),
        Some(&Constant::Fixnum(3))
    );

    let complex_parts = function
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::Complex { real, imaginary } => Some((*real, *imaginary)),
            _ => None,
        });
    let (real, imaginary) =
        complex_parts.ok_or_else(|| std::io::Error::other("complex constant is missing"))?;
    assert_eq!(constant_at(function, real), Some(&Constant::Fixnum(2)));
    assert_eq!(constant_at(function, imaginary), Some(&Constant::Fixnum(5)));
    Ok(())
}

fn assert_general_array(function: &Function) -> TestResult<()> {
    let descriptor = function
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::LiteralObject {
                identity: 41,
                value,
            } => Some(*value),
            _ => None,
        });
    let descriptor = descriptor
        .and_then(|index| constant_at(function, index))
        .ok_or_else(|| std::io::Error::other("general array descriptor is missing"))?;
    let Constant::Structure {
        kind: StructureKind::Array {
            dimensions,
            element_type,
        },
        elements,
    } = descriptor
    else {
        return Err(std::io::Error::other("general array descriptor has the wrong shape").into());
    };
    assert_eq!(dimensions, &[2]);
    assert_eq!(*element_type, ArrayElementType::Fixnum);
    assert_eq!(elements.len(), 2);
    assert_eq!(
        constant_at(function, elements[0]),
        Some(&Constant::Fixnum(11))
    );
    assert_eq!(
        constant_at(function, elements[1]),
        Some(&Constant::Fixnum(13))
    );
    Ok(())
}

fn assert_specialized_array(function: &Function) -> TestResult<()> {
    let descriptor = function
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::LiteralObject {
                identity: 42,
                value,
            } => Some(*value),
            _ => None,
        });
    let descriptor = descriptor
        .and_then(|index| constant_at(function, index))
        .ok_or_else(|| std::io::Error::other("specialized array descriptor is missing"))?;
    assert!(matches!(
        descriptor,
        Constant::Structure {
            kind: StructureKind::SpecializedArray {
                element_type: SpecializedArrayElementType::Character,
            },
            elements,
        } if elements.len() == 2
            && constant_at(function, elements[0]) == Some(&Constant::Character(65))
            && constant_at(function, elements[1]) == Some(&Constant::Character(66))
    ));
    Ok(())
}

#[test]
fn ratio_complex_and_array_literals_keep_their_ir_constant_shapes() -> TestResult<()> {
    let (form, symbols) = literal_form()?;
    let verified = form.verify(&symbols)?;
    let lowered = ncl_hir::lower::lower(&verified)?;
    assert_ratio_and_complex_constants(&lowered.entry)?;
    assert_general_array(&lowered.entry)?;
    assert_specialized_array(&lowered.entry)?;
    // Ratio, complex, and array literal shapes follow the CLHS reader datum contracts: Body/02_cbab, Body/02_cbc, and Body/15_ab.
    Ok(())
}

#[test]
fn array_element_types_survive_lowering() -> TestResult<()> {
    let (_, mut builder, symbols) = context(12, "arrays")?;
    let scope = builder.root_scope();
    let cases = [
        (LiteralElementType::T, ArrayElementType::T),
        (LiteralElementType::Bit, ArrayElementType::Bit),
        (LiteralElementType::Character, ArrayElementType::Character),
        (LiteralElementType::BaseChar, ArrayElementType::BaseChar),
        (LiteralElementType::Fixnum, ArrayElementType::Fixnum),
        (LiteralElementType::Signed, ArrayElementType::Signed),
        (LiteralElementType::Unsigned, ArrayElementType::Unsigned),
        (
            LiteralElementType::SingleFloat,
            ArrayElementType::SingleFloat,
        ),
        (
            LiteralElementType::DoubleFloat,
            ArrayElementType::DoubleFloat,
        ),
    ];
    for (index, (element_type, _)) in cases.iter().enumerate() {
        let node = literal(
            &mut builder,
            scope,
            Literal::Array {
                identity: u32::try_from(index)?,
                dimensions: vec![0],
                element_type: *element_type,
                elements: Vec::new(),
            },
        )?;
        builder.add_root(node)?;
    }
    let form = builder.finish()?;
    let lowered = ncl_hir::lower::lower(&form.verify(&symbols)?)?;
    for (index, (_, expected)) in cases.iter().enumerate() {
        let identity = u32::try_from(index)?;
        let descriptor = lowered
            .entry
            .constants
            .iter()
            .find_map(|constant| match constant {
                Constant::LiteralObject {
                    identity: actual,
                    value,
                } if *actual == identity => constant_at(&lowered.entry, *value),
                _ => None,
            });
        assert!(
            matches!(descriptor, Some(Constant::Structure {
            kind: StructureKind::Array { dimensions, element_type },
            elements,
        }) if dimensions == &[0] && element_type == expected && elements.is_empty()),
            "array element type {expected:?}"
        );
    }
    Ok(())
}

#[test]
fn specialized_arrays_preserve_element_representation() -> TestResult<()> {
    let (_, mut builder, symbols) = context(13, "specialized arrays")?;
    let scope = builder.root_scope();
    let cases = [
        (LiteralElementType::T, None),
        (
            LiteralElementType::Bit,
            Some(SpecializedArrayElementType::Bit),
        ),
        (
            LiteralElementType::Character,
            Some(SpecializedArrayElementType::Character),
        ),
        (
            LiteralElementType::BaseChar,
            Some(SpecializedArrayElementType::BaseChar),
        ),
        (
            LiteralElementType::Fixnum,
            Some(SpecializedArrayElementType::Fixnum),
        ),
        (
            LiteralElementType::Signed,
            Some(SpecializedArrayElementType::Signed),
        ),
        (
            LiteralElementType::Unsigned,
            Some(SpecializedArrayElementType::Unsigned),
        ),
        (
            LiteralElementType::SingleFloat,
            Some(SpecializedArrayElementType::SingleFloat),
        ),
        (
            LiteralElementType::DoubleFloat,
            Some(SpecializedArrayElementType::DoubleFloat),
        ),
    ];
    for (index, (element_type, _)) in cases.iter().enumerate() {
        let node = literal(
            &mut builder,
            scope,
            Literal::SpecializedArray {
                identity: u32::try_from(index)?,
                element_type: *element_type,
                elements: Vec::new(),
            },
        )?;
        builder.add_root(node)?;
    }
    let form = builder.finish()?;
    let lowered = ncl_hir::lower::lower(&form.verify(&symbols)?)?;
    for (index, (_, expected)) in cases.iter().enumerate() {
        let identity = u32::try_from(index)?;
        let descriptor = lowered
            .entry
            .constants
            .iter()
            .find_map(|constant| match constant {
                Constant::LiteralObject {
                    identity: actual,
                    value,
                } if *actual == identity => constant_at(&lowered.entry, *value),
                _ => None,
            });
        match (expected, descriptor) {
            (
                Some(expected),
                Some(Constant::Structure {
                    kind: StructureKind::SpecializedArray { element_type },
                    elements,
                }),
            ) => {
                assert_eq!(element_type, expected);
                assert!(elements.is_empty());
            }
            (
                None,
                Some(Constant::Structure {
                    kind:
                        StructureKind::Array {
                            dimensions,
                            element_type: ArrayElementType::T,
                        },
                    elements,
                }),
            ) => {
                assert_eq!(dimensions, &[0]);
                assert!(elements.is_empty());
            }
            _ => return Err(format!("wrong descriptor for {identity}").into()),
        }
    }
    Ok(())
}

#[test]
fn float_literals_are_converted_to_word_without_losing_their_values() -> TestResult<()> {
    for (index, literal, expected) in [
        (
            0,
            NumberLiteral::SingleFloat(1.5_f32.to_bits()),
            Constant::SingleFloat(1.5),
        ),
        (
            1,
            NumberLiteral::DoubleFloat((-2.25_f64).to_bits()),
            Constant::DoubleFloat(-2.25),
        ),
    ] {
        let (_, mut builder, symbols) = context(20 + index, "float")?;
        let scope = builder.root_scope();
        let root = super::literal(&mut builder, scope, Literal::Number(literal))?;
        builder.add_root(root)?;
        let form = builder.finish()?;
        let lowered = ncl_hir::lower::lower(&form.verify(&symbols)?)?;
        let returned = lowered
            .entry
            .blocks
            .iter()
            .find_map(|block| match &block.terminator {
                Terminator::Return { values } => values.first().copied(),
                _ => None,
            })
            .ok_or("float result is not returned")?;
        assert_eq!(
            constant_for_value(&lowered.entry, returned),
            Some(&expected)
        );
        assert!(
            lowered
                .entry
                .blocks
                .iter()
                .flat_map(|block| &block.ops)
                .any(|op| matches!(
                    op.kind,
                    OpKind::Convert {
                        op: ncl_ir::Convert::F64ToWord,
                        ..
                    }
                ))
        );
    }
    Ok(())
}
