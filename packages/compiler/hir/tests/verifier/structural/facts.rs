use super::*;

#[test]
fn an_equivalent_guard_must_be_an_existing_checked_type_node() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(17)?;
    let value = ValueId::try_from_index(fixture.form, 0)?;
    let producer = fixture.add_node(fixture.root, NodeKind::Literal(crate::node::Literal::Nil))?;
    let expected = TypeSpecConstId::try_from_index(fixture.form, 0)?;
    let _ = fixture.values.insert(value);
    let _ = fixture.value_producers.insert(value, producer);
    let _ = fixture.constants.insert(expected);
    let accepted_type = fixture.types.empty();
    let check = fixture.add_node(
        fixture.root,
        NodeKind::CheckType {
            value,
            accepted_type,
            expected_type: expected,
            source_origin: fixture.origin,
        },
    )?;
    let function = fixture.add_lambda(fixture.root)?;
    let cfg = conditional_cfg(fixture.form, function, check, false, &[producer], &[])?;
    let _ = fixture.facts.add(FactRecord::new(
        FactDomain::Type,
        0,
        fixture.origin,
        FactProvenance::Guard,
        FactCertainty::Proven,
        FactAuthorization::ElideTypeCheck {
            value,
            value_type: fixture.types.any(),
            accepted_type,
            expected_type: expected,
            equivalent_guard: Some(check),
        },
    ))?;
    assert_eq!(fixture.verify(&cfg), Ok(()));
    Ok(())
}

#[test]
fn check_elision_rejects_unproven_or_mismatched_evidence() -> Result<(), Box<dyn Error>> {
    for case in 0..4 {
        let mut fixture = Fixture::new(50 + case)?;
        let value = ValueId::try_from_index(fixture.form, 0)?;
        let producer =
            fixture.add_node(fixture.root, NodeKind::Literal(crate::node::Literal::Nil))?;
        let expected = TypeSpecConstId::try_from_index(fixture.form, 0)?;
        let _ = fixture.values.insert(value);
        let _ = fixture.value_producers.insert(value, producer);
        let _ = fixture.constants.insert(expected);
        let accepted_type = fixture.types.empty();
        let check = fixture.add_node(
            fixture.root,
            NodeKind::CheckType {
                value,
                accepted_type,
                expected_type: expected,
                source_origin: fixture.origin,
            },
        )?;
        let function = fixture.add_lambda(fixture.root)?;
        let cfg = conditional_cfg(fixture.form, function, check, false, &[producer], &[])?;
        let (domain, provenance, guard) = match case {
            0 => (FactDomain::Type, FactProvenance::Inferred, Some(producer)),
            1 => (FactDomain::Type, FactProvenance::Inferred, None),
            2 => (FactDomain::Type, FactProvenance::Guard, None),
            _ => (FactDomain::Type, FactProvenance::Inferred, Some(check)),
        };
        let value_type = if case == 2 {
            accepted_type
        } else {
            fixture.types.any()
        };
        let fact = fixture.facts.add(FactRecord::new(
            domain,
            0,
            fixture.origin,
            provenance,
            FactCertainty::Proven,
            FactAuthorization::ElideTypeCheck {
                value,
                value_type,
                accepted_type,
                expected_type: expected,
                equivalent_guard: guard,
            },
        ))?;
        let expected_error = if case == 1 {
            VerifyError::UnprovenCheckElision(fact)
        } else {
            VerifyError::InvalidCheckElision(fact)
        };
        assert_eq!(fixture.verify(&cfg), Err(expected_error), "case {case}");
    }
    Ok(())
}
