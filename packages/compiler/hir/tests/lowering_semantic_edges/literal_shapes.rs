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
