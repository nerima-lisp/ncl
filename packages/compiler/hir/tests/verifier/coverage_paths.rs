use std::error::Error;

use super::{form_builder, symbol_table};
use ncl_hir::binding::LocalFunctionKind;
use ncl_hir::cl_type::{
    ArrayDimensions, ArrayType, BuiltinType, FunctionParameters, FunctionType, MemberValue,
    OpaqueOperand,
};
use ncl_hir::node::{LetBinding, LetKind, LocalFunctionDefinition, NodeKind};
use ncl_hir::{
    CompilationUnitId, FormId, HirDeclaration, HirQuality, LambdaAux, LambdaSignature, Literal,
    OptimizationPolicy, OptimizationSetting, ScopeMetadata, SymbolId, VerifyError,
};

#[test]
fn composite_type_operands_remain_owned_and_verifiable() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(40), 0);
    let specifier = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let class = SymbolId::try_from_index(form.compilation_unit(), 1)?;
    let member_symbol = SymbolId::try_from_index(form.compilation_unit(), 2)?;
    let source_symbol = SymbolId::try_from_index(form.compilation_unit(), 3)?;
    let mut builder = form_builder(form)?;
    let constant = builder.add_type_spec_constant(Literal::Symbol(source_symbol))?;
    let types = builder.types_mut();
    let integer = types.named(BuiltinType::Integer)?;
    let member = types.member(vec![
        MemberValue::Integer(17),
        MemberValue::Symbol(member_symbol),
    ])?;
    let union = types.union([integer, member])?;
    let intersection = types.intersection([union, integer])?;
    let complement = types.complement(intersection)?;
    let cons = types.cons(integer, complement)?;
    let array = types.array(ArrayType {
        element_type: Some(cons),
        dimensions: ArrayDimensions::Axes(vec![Some(1), None]),
        simple: true,
    })?;
    let fixed_function = types.function(FunctionType {
        parameters: FunctionParameters::Fixed(vec![array, integer]),
        returns: cons,
    })?;
    let values = types.multiple_values([fixed_function, member])?;
    let class_type = types.class(class)?;
    let opaque = types.opaque(
        specifier,
        [
            OpaqueOperand::Type(values),
            OpaqueOperand::Constant(constant),
            OpaqueOperand::Symbol(source_symbol),
        ],
    )?;
    let _ = types.function(FunctionType {
        parameters: FunctionParameters::Any,
        returns: class_type,
    })?;
    let _ = types.array(ArrayType {
        element_type: None,
        dimensions: ArrayDimensions::Any,
        simple: false,
    })?;

    let hir = builder.finish()?;
    assert!(hir.types().get(opaque).is_some());
    assert!(
        hir.verify(&symbol_table(form, &["TYPE", "CLASS", "MEMBER", "SOURCE"])?)
            .is_ok()
    );
    Ok(())
}

#[test]
fn declaration_variants_preserve_symbols_types_and_opaque_operands() -> Result<(), Box<dyn Error>> {
    let unit = CompilationUnitId::new(46);
    let form = FormId::new(unit, 0);
    let mut builder = form_builder(form)?;
    let root = builder.root_scope();
    let special = SymbolId::try_from_index(unit, 0)?;
    let inline = SymbolId::try_from_index(unit, 1)?;
    let notinline = SymbolId::try_from_index(unit, 2)?;
    let unknown_quality = SymbolId::try_from_index(unit, 3)?;
    let dynamic = SymbolId::try_from_index(unit, 4)?;
    let ignored = SymbolId::try_from_index(unit, 5)?;
    let ignorable = SymbolId::try_from_index(unit, 6)?;
    let unknown_name = SymbolId::try_from_index(unit, 7)?;
    let operand_a = SymbolId::try_from_index(unit, 8)?;
    let operand_b = SymbolId::try_from_index(unit, 9)?;
    let declarations = vec![
        HirDeclaration::Special {
            names: vec![special],
        },
        HirDeclaration::Inline {
            names: vec![inline],
        },
        HirDeclaration::Notinline {
            names: vec![notinline],
        },
        HirDeclaration::Optimize {
            settings: vec![
                OptimizationSetting {
                    quality: HirQuality::Speed,
                    value: 3,
                },
                OptimizationSetting {
                    quality: HirQuality::Unknown(unknown_quality),
                    value: 2,
                },
            ],
        },
        HirDeclaration::DynamicExtent {
            names: vec![dynamic],
        },
        HirDeclaration::Ignore {
            names: vec![ignored],
        },
        HirDeclaration::Ignorable {
            names: vec![ignorable],
        },
        HirDeclaration::Unknown {
            name: unknown_name,
            arguments: vec![Literal::Cons(
                Box::new(Literal::Symbol(operand_a)),
                Box::new(Literal::Vector(vec![Literal::Symbol(operand_b)])),
            )],
        },
    ];
    builder.set_scope_metadata(
        root,
        ScopeMetadata {
            declarations: declarations.clone(),
            policy: OptimizationPolicy::default(),
        },
    )?;
    let hir = builder.finish()?;
    let metadata = hir
        .scope_metadata()
        .get(&root)
        .ok_or("root declarations were not retained")?;
    assert_eq!(metadata.declarations, declarations);
    assert!(
        hir.verify(&symbol_table(
            form,
            &[
                "SPECIAL",
                "INLINE",
                "NOTINLINE",
                "QUALITY",
                "DYNAMIC",
                "IGNORE",
                "IGNORABLE",
                "DECLARATION",
                "CAR",
                "CDR",
            ],
        )?)
        .is_ok()
    );
    Ok(())
}

#[test]
fn sequence_body_forms_may_use_a_descendant_scope() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(47), 0);
    let mut builder = form_builder(form)?;
    let root = builder.root_scope();
    let body_scope = builder.bindings_mut().push_scope(root)?;
    let value = builder.alloc_node(body_scope, NodeKind::Literal(Literal::Nil))?;
    builder.alloc_node(
        root,
        NodeKind::Sequence {
            body_scope,
            forms: vec![value],
        },
    )?;

    let hir = builder.finish()?;
    assert!(hir.verify(&symbol_table(form, &[])?).is_ok());
    Ok(())
}

#[test]
fn local_function_parameters_require_a_distinct_body_scope() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(48), 0);
    let function_symbol = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let parameter_symbol = SymbolId::try_from_index(form.compilation_unit(), 1)?;
    let mut builder = form_builder(form)?;
    builder.register_symbol(function_symbol)?;
    builder.register_symbol(parameter_symbol)?;
    let root = builder.root_scope();
    let body_scope = builder.bindings_mut().push_scope(root)?;
    let function = builder
        .bindings_mut()
        .bind_function(body_scope, function_symbol)?;
    let parameter = builder
        .bindings_mut()
        .bind_variable(root, parameter_symbol)?;
    let local_functions = builder.alloc_node(
        root,
        NodeKind::LocalFunctions {
            kind: LocalFunctionKind::Flet,
            body_scope,
            definitions: vec![LocalFunctionDefinition {
                binding: function,
                definition_scope: root,
                parameters: vec![parameter],
                body_scope: root,
                body: Vec::new(),
            }],
            body: Vec::new(),
        },
    )?;

    let hir = builder.finish()?;
    assert!(matches!(
        hir.verify(&symbol_table(form, &["FUNCTION", "PARAMETER"])?),
        Err(VerifyError::InvalidBindingScopes(actual)) if actual == local_functions
    ));
    Ok(())
}

#[test]
fn parallel_let_initializer_scope_must_match_its_parent() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(49), 0);
    let symbol = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let mut builder = form_builder(form)?;
    builder.register_symbol(symbol)?;
    let root = builder.root_scope();
    let wrong_initializer_scope = builder.bindings_mut().push_scope(root)?;
    let body_scope = builder.bindings_mut().push_scope(root)?;
    let variable = builder.bindings_mut().bind_variable(body_scope, symbol)?;
    let let_node = builder.alloc_node(
        root,
        NodeKind::Let {
            kind: LetKind::Parallel,
            bindings: vec![LetBinding {
                binding: variable,
                initializer: None,
            }],
            initializer_scopes: vec![wrong_initializer_scope],
            binding_scopes: vec![body_scope],
            body_scope,
            body: Vec::new(),
        },
    )?;

    let hir = builder.finish()?;
    assert!(matches!(
        hir.verify(&symbol_table(form, &["VARIABLE"])?),
        Err(VerifyError::InvalidBindingScopes(actual)) if actual == let_node
    ));
    Ok(())
}

#[test]
fn sequential_let_body_scope_must_include_its_bindings() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(50), 0);
    let symbol = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let mut builder = form_builder(form)?;
    builder.register_symbol(symbol)?;
    let root = builder.root_scope();
    let binding_scope = builder.bindings_mut().push_scope(root)?;
    let variable = builder
        .bindings_mut()
        .bind_variable(binding_scope, symbol)?;
    let let_node = builder.alloc_node(
        root,
        NodeKind::Let {
            kind: LetKind::Sequential,
            bindings: vec![LetBinding {
                binding: variable,
                initializer: None,
            }],
            initializer_scopes: vec![root],
            binding_scopes: vec![binding_scope],
            body_scope: root,
            body: Vec::new(),
        },
    )?;

    let hir = builder.finish()?;
    assert!(matches!(
        hir.verify(&symbol_table(form, &["VARIABLE"])?),
        Err(VerifyError::InvalidBindingScopes(actual)) if actual == let_node
    ));
    Ok(())
}

#[test]
fn lambda_aux_without_an_initializer_verifies_as_a_nil_default() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(51), 0);
    let symbol = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let mut builder = form_builder(form)?;
    builder.register_symbol(symbol)?;
    let root = builder.root_scope();
    let body_scope = builder.bindings_mut().push_scope(root)?;
    let binding = builder.bindings_mut().bind_variable(body_scope, symbol)?;
    let lambda = builder.alloc_node(
        root,
        NodeKind::Lambda {
            parameters: vec![binding],
            body_scope,
            body: Vec::new(),
        },
    )?;
    builder.set_lambda_signature_for_lambda(
        lambda,
        LambdaSignature {
            required: Vec::new(),
            optional: Vec::new(),
            rest: None,
            keys: Vec::new(),
            allow_other_keys: false,
            aux: vec![LambdaAux {
                binding,
                default: None,
                initializer_scope: root,
            }],
        },
    )?;
    builder.add_root(lambda)?;

    let hir = builder.finish()?;
    assert!(hir.verify(&symbol_table(form, &["AUX"])?).is_ok());
    Ok(())
}

#[test]
fn local_function_signature_search_skips_unrelated_nodes() -> Result<(), Box<dyn Error>> {
    let form = FormId::new(CompilationUnitId::new(52), 0);
    let function_name = SymbolId::try_from_index(form.compilation_unit(), 0)?;
    let mut builder = form_builder(form)?;
    builder.register_symbol(function_name)?;
    let root = builder.root_scope();
    let unrelated = builder.alloc_node(root, NodeKind::Literal(Literal::Nil))?;
    let group = builder.bindings_mut().bind_local_functions(
        root,
        LocalFunctionKind::Flet,
        &[function_name],
    )?;
    let definition = group
        .definitions
        .first()
        .copied()
        .ok_or("FLET definition is missing")?;
    let local_functions = builder.alloc_node(
        root,
        NodeKind::LocalFunctions {
            kind: LocalFunctionKind::Flet,
            body_scope: group.body_scope,
            definitions: vec![LocalFunctionDefinition {
                binding: definition.binding,
                definition_scope: definition.definition_scope,
                parameters: Vec::new(),
                body_scope: root,
                body: Vec::new(),
            }],
            body: Vec::new(),
        },
    )?;
    builder.set_lambda_signature_for_local_function(
        definition.binding,
        LambdaSignature {
            required: Vec::new(),
            optional: Vec::new(),
            rest: None,
            keys: Vec::new(),
            allow_other_keys: false,
            aux: Vec::new(),
        },
    )?;
    builder.add_root(unrelated)?;
    builder.add_root(local_functions)?;

    let hir = builder.finish()?;
    assert!(hir.verify(&symbol_table(form, &["F"])?).is_ok());
    Ok(())
}
