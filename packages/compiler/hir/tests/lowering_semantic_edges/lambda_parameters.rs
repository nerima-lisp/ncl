use super::*;

fn rest_and_key_form() -> TestResult<(ncl_hir::HirForm, SymbolTable)> {
    let (form, mut builder, mut symbols) = context(
        2,
        "(lambda (&rest tail &key count &allow-other-keys) (values tail count))",
    )?;
    let definition_scope = builder.root_scope();
    let rest_scope = builder.bindings_mut().push_scope(definition_scope)?;
    let rest_name = intern_symbol(form, &mut builder, &mut symbols, "COMMON-LISP-USER", "TAIL")?;
    let rest_binding = builder
        .bindings_mut()
        .bind_variable(rest_scope, rest_name)?;
    let key_scope = builder.bindings_mut().push_scope(rest_scope)?;
    let key_name = intern_symbol(
        form,
        &mut builder,
        &mut symbols,
        "COMMON-LISP-USER",
        "COUNT",
    )?;
    let key_binding = builder.bindings_mut().bind_variable(key_scope, key_name)?;
    let keyword = intern_symbol(form, &mut builder, &mut symbols, "KEYWORD", "COUNT")?;
    let rest_reference = builder.alloc_node(
        key_scope,
        NodeKind::VariableReference {
            target: VariableTarget::Lexical(rest_binding),
        },
    )?;
    let key_reference = builder.alloc_node(
        key_scope,
        NodeKind::VariableReference {
            target: VariableTarget::Lexical(key_binding),
        },
    )?;
    builder.bindings_mut().record_use(
        rest_binding,
        rest_reference,
        ncl_hir::binding::BindingUseKind::Read,
    )?;
    builder.bindings_mut().record_use(
        key_binding,
        key_reference,
        ncl_hir::binding::BindingUseKind::Read,
    )?;
    let body = builder.alloc_node(
        key_scope,
        NodeKind::MultipleValues(MultipleValueOperation::Produce {
            values: vec![rest_reference, key_reference],
        }),
    )?;
    let lambda = builder.alloc_node(
        definition_scope,
        NodeKind::Lambda {
            parameters: vec![key_binding],
            body_scope: key_scope,
            body: vec![body],
        },
    )?;
    builder.set_lambda_signature_for_lambda(
        lambda,
        LambdaSignature {
            required: Vec::new(),
            optional: Vec::new(),
            rest: Some(rest_binding),
            keys: vec![LambdaKey {
                keyword,
                binding: key_binding,
                default: None,
                initializer_scope: rest_scope,
                supplied_p: None,
            }],
            allow_other_keys: true,
            aux: Vec::new(),
        },
    )?;
    builder.add_root(lambda)?;
    Ok((builder.finish()?, symbols))
}

#[test]
fn rest_and_key_parameters_lower_from_the_same_remaining_argument_list() -> TestResult<()> {
    let (form, symbols) = rest_and_key_form()?;
    let verified = form.verify(&symbols)?;
    let lowered = ncl_hir::lower::lower(&verified)?;
    let function = lowered
        .nested
        .first()
        .ok_or_else(|| std::io::Error::other("lowered lambda is missing"))?;
    let rest_list = function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::Builtin { name, args, .. } if name == "make-rest-list" => {
                assert_eq!(args.len(), 2);
                assert_eq!(
                    constant_for_value(function, args[1]),
                    Some(&Constant::Fixnum(0))
                );
                operation.results.first().map(|(value, _)| *value)
            }
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("rest argument list is missing"))?;
    let keyword_check = function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::Builtin { name, args, .. } if name == "check-keywords" => Some(args),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("keyword validation is missing"))?;
    assert_eq!(keyword_check.first(), Some(&rest_list));
    assert_eq!(
        keyword_check
            .get(1)
            .and_then(|value| constant_for_value(function, *value)),
        Some(&Constant::T)
    );
    let keyword_value = function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::Builtin { name, args, .. } if name == "keyword-value" => Some(args),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("keyword value lookup is missing"))?;
    assert_eq!(keyword_value.first(), Some(&rest_list));
    assert!(matches!(
        keyword_value
            .get(1)
            .and_then(|value| constant_for_value(function, *value)),
        Some(Constant::Symbol { package, name }) if package == "KEYWORD" && name == "COUNT"
    ));
    let produced_values = function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::SetMultipleValues { values } => Some(values),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("lambda body values are missing"))?;
    assert_eq!(produced_values.len(), 2);
    assert_eq!(produced_values.first(), Some(&rest_list));
    // &REST receives remaining arguments, while &KEY reads those same arguments; CLHS HyperSpec Body/03_dac.
    Ok(())
}
