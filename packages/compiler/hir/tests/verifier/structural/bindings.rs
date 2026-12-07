use super::*;

#[test]
fn lexical_assignment_must_appear_in_binding_write_set() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(53)?;
    let function = fixture.add_lambda(fixture.root)?;
    let symbol = fixture.insert_symbols_through(0)?;
    let binding = fixture.bindings.bind_variable(fixture.root, symbol)?;
    let value = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let assignment = fixture.add_node(
        fixture.root,
        NodeKind::Assignment {
            target: node::VariableTarget::Lexical(binding),
            value,
        },
    )?;
    fixture.roots.push(assignment);
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(
        fixture.verify(&cfg),
        Err(VerifyError::MissingBindingWrite {
            binding,
            node: assignment,
        })
    );
    Ok(())
}

#[test]
fn multiple_value_bind_uses_a_private_body_scope() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::new(18)?;
    let symbol = fixture.insert_symbols_through(4)?;
    let body_scope = fixture.bindings.push_scope(fixture.root)?;
    let binding = fixture.bindings.bind_variable(body_scope, symbol)?;
    let reference = fixture.add_node(
        body_scope,
        NodeKind::VariableReference {
            target: node::VariableTarget::Lexical(binding),
        },
    )?;
    let value = fixture.add_node(fixture.root, NodeKind::Literal(node::Literal::Nil))?;
    let _ = fixture.add_node(
        fixture.root,
        NodeKind::MultipleValues(MultipleValueOperation::Bind {
            value,
            bindings: vec![binding],
            body_scope,
            body: vec![reference],
        }),
    )?;
    let function = fixture.add_lambda(fixture.root)?;
    let cfg = return_cfg(fixture.form, function)?;
    assert_eq!(fixture.verify(&cfg), Ok(()));

    let mut invalid = Fixture::new(19)?;
    let symbol = invalid.insert_symbols_through(5)?;
    let body_scope = invalid.bindings.push_scope(invalid.root)?;
    let binding = invalid.bindings.bind_variable(body_scope, symbol)?;
    let wrong_scope = invalid.add_node(invalid.root, NodeKind::Literal(node::Literal::Nil))?;
    let value = invalid.add_node(invalid.root, NodeKind::Literal(node::Literal::Nil))?;
    let _ = invalid.add_node(
        invalid.root,
        NodeKind::MultipleValues(MultipleValueOperation::Bind {
            value,
            bindings: vec![binding],
            body_scope,
            body: vec![wrong_scope],
        }),
    )?;
    let function = invalid.add_lambda(invalid.root)?;
    let cfg = return_cfg(invalid.form, function)?;
    assert!(matches!(
        invalid.verify(&cfg),
        Err(VerifyError::InvalidScope(_))
    ));
    Ok(())
}

#[test]
fn nonempty_binders_cannot_reuse_the_parent_scope() -> Result<(), Box<dyn Error>> {
    let mut lambda = Fixture::new(20)?;
    let symbol = lambda.insert_symbols_through(6)?;
    let parameter = lambda.bindings.bind_variable(lambda.root, symbol)?;
    let function = lambda.add_node(
        lambda.root,
        NodeKind::Lambda {
            parameters: vec![parameter],
            body_scope: lambda.root,
            body: Vec::new(),
        },
    )?;
    let cfg = return_cfg(lambda.form, function)?;
    assert!(matches!(
        lambda.verify(&cfg),
        Err(VerifyError::InvalidBindingScopes(_))
    ));

    let mut parallel = Fixture::new(21)?;
    let symbol = parallel.insert_symbols_through(7)?;
    let binding = parallel.bindings.bind_variable(parallel.root, symbol)?;
    let _ = parallel.add_node(
        parallel.root,
        NodeKind::Let {
            kind: node::LetKind::Parallel,
            bindings: vec![node::LetBinding {
                binding,
                initializer: None,
            }],
            initializer_scopes: vec![parallel.root],
            binding_scopes: vec![parallel.root],
            body_scope: parallel.root,
            body: Vec::new(),
        },
    )?;
    let function = parallel.add_lambda(parallel.root)?;
    let cfg = return_cfg(parallel.form, function)?;
    assert!(matches!(
        parallel.verify(&cfg),
        Err(VerifyError::InvalidBindingScopes(_))
    ));
    Ok(())
}

#[test]
fn sequential_let_initializers_match_the_previous_binding_scope() -> Result<(), Box<dyn Error>> {
    let mut valid = Fixture::new(25)?;
    let first_symbol = valid.insert_symbols_through(1)?;
    let second_symbol = SymbolId::try_from_index(valid.form.compilation_unit(), 0)?;
    let first_scope = valid.bindings.push_scope(valid.root)?;
    let second_scope = valid.bindings.push_scope(first_scope)?;
    let first_binding = valid.bindings.bind_variable(first_scope, first_symbol)?;
    let second_binding = valid.bindings.bind_variable(second_scope, second_symbol)?;
    let first_initializer = valid.add_node(valid.root, NodeKind::Literal(node::Literal::Nil))?;
    let second_initializer = valid.add_node(first_scope, NodeKind::Literal(node::Literal::Nil))?;
    let root = valid.root;
    let _ = add_let(
        &mut valid,
        node::LetKind::Sequential,
        vec![
            node::LetBinding {
                binding: first_binding,
                initializer: Some(first_initializer),
            },
            node::LetBinding {
                binding: second_binding,
                initializer: Some(second_initializer),
            },
        ],
        vec![root, first_scope],
        vec![first_scope, second_scope],
        second_scope,
    )?;
    let function = valid.add_lambda(valid.root)?;
    let cfg = return_cfg(valid.form, function)?;
    assert_eq!(valid.verify(&cfg), Ok(()));

    let mut invalid = Fixture::new(26)?;
    let first_symbol = invalid.insert_symbols_through(1)?;
    let second_symbol = SymbolId::try_from_index(invalid.form.compilation_unit(), 0)?;
    let first_scope = invalid.bindings.push_scope(invalid.root)?;
    let second_scope = invalid.bindings.push_scope(first_scope)?;
    let first_binding = invalid.bindings.bind_variable(first_scope, first_symbol)?;
    let second_binding = invalid
        .bindings
        .bind_variable(second_scope, second_symbol)?;
    let first_initializer =
        invalid.add_node(invalid.root, NodeKind::Literal(node::Literal::Nil))?;
    let second_initializer =
        invalid.add_node(invalid.root, NodeKind::Literal(node::Literal::Nil))?;
    let root = invalid.root;
    let let_node = add_let(
        &mut invalid,
        node::LetKind::Sequential,
        vec![
            node::LetBinding {
                binding: first_binding,
                initializer: Some(first_initializer),
            },
            node::LetBinding {
                binding: second_binding,
                initializer: Some(second_initializer),
            },
        ],
        vec![root, first_scope],
        vec![first_scope, second_scope],
        second_scope,
    )?;
    let function = invalid.add_lambda(invalid.root)?;
    let cfg = return_cfg(invalid.form, function)?;
    assert_eq!(
        invalid.verify(&cfg),
        Err(VerifyError::InvalidBindingScopes(let_node))
    );
    Ok(())
}

#[test]
fn let_bindings_reject_wrong_initializer_and_binding_scopes() -> Result<(), Box<dyn Error>> {
    for case in 0..3 {
        let mut fixture = Fixture::new(70 + case)?;
        let symbol = fixture.insert_symbols_through(0)?;
        let child = fixture.bindings.push_scope(fixture.root)?;
        let other = fixture.bindings.push_scope(fixture.root)?;
        let binding = fixture.bindings.bind_variable(child, symbol)?;
        let initializer_scope = if case == 0 { child } else { fixture.root };
        let initializer =
            fixture.add_node(initializer_scope, NodeKind::Literal(node::Literal::Nil))?;
        let kind = if case == 2 {
            node::LetKind::Sequential
        } else {
            node::LetKind::Parallel
        };
        let body_scope = if case == 2 { other } else { child };
        let binding_scope = if case == 1 { other } else { child };
        let root = fixture.root;
        let let_node = add_let(
            &mut fixture,
            kind,
            vec![node::LetBinding {
                binding,
                initializer: Some(initializer),
            }],
            vec![root],
            vec![binding_scope],
            body_scope,
        )?;
        let function = fixture.add_lambda(root)?;
        let cfg = return_cfg(fixture.form, function)?;
        assert_eq!(
            fixture.verify(&cfg),
            Err(VerifyError::InvalidBindingScopes(let_node)),
            "case {case}"
        );
    }
    Ok(())
}
