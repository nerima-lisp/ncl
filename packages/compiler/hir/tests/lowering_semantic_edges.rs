//! Observable behavior tests for HIR lowering.

use std::error::Error;

use ncl_hir::{
    CallTarget, CleanupId, CompilationUnitId, FormId, HirFormBuilder, LambdaKey, LambdaSignature,
    Literal, LiteralElementType, MultipleValueOperation, NodeId, NodeKind, NumberLiteral,
    SourceFiles, SourceOrigins, SymbolId, SymbolTable, VariableTarget,
};
use ncl_ir::{
    ArrayElementType, BlockId, Constant, Function, HandlerKind, Op, OpKind,
    SpecializedArrayElementType, StructureKind, Terminator, ValueId,
};

type TestResult<T> = Result<T, Box<dyn Error>>;

fn context(form_index: u32, source: &str) -> TestResult<(FormId, HirFormBuilder, SymbolTable)> {
    let compilation_unit = CompilationUnitId::new(0);
    let form = FormId::new(compilation_unit, form_index);
    let mut files = SourceFiles::new(compilation_unit);
    let file = files.add("lowering-semantic-edges.lisp", source)?;
    let span = files.span(file, 0, source.len())?;
    let mut origins = SourceOrigins::new(form);
    let origin = origins.add_source(&files, file, span)?;
    let builder = HirFormBuilder::new(form, origins, origin)?;
    Ok((form, builder, SymbolTable::new(compilation_unit)))
}

fn intern_symbol(
    form: FormId,
    builder: &mut HirFormBuilder,
    symbols: &mut SymbolTable,
    package: &str,
    name: &str,
) -> TestResult<SymbolId> {
    let symbol = symbols.intern(form, Some(package), name, None)?;
    builder.register_symbol(symbol)?;
    Ok(symbol)
}

fn literal(
    builder: &mut HirFormBuilder,
    scope: ncl_hir::ScopeId,
    value: Literal,
) -> TestResult<NodeId> {
    Ok(builder.alloc_node(scope, NodeKind::Literal(value))?)
}

fn constant_at(function: &Function, index: ncl_ir::ConstantIndex) -> Option<&Constant> {
    function.constants.get(usize::try_from(index.0).ok()?)
}

fn constant_for_value(function: &Function, value: ValueId) -> Option<&Constant> {
    let operation = function
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find(|operation| operation.results.iter().any(|(result, _)| *result == value))?;
    match &operation.kind {
        OpKind::Const { result } => constant_at(function, *result),
        OpKind::Convert { value, .. } | OpKind::Move { value } => {
            constant_for_value(function, *value)
        }
        _ => None,
    }
}

fn named_call_in_block<'a>(
    function: &'a Function,
    block: BlockId,
    package: &str,
    name: &str,
) -> Option<&'a Op> {
    let block = function
        .blocks
        .iter()
        .find(|candidate| candidate.id == block)?;
    let symbol = block.ops.iter().find_map(|operation| {
        let OpKind::Const { result } = &operation.kind else {
            return None;
        };
        matches!(
            constant_at(function, *result),
            Some(Constant::Symbol {
                package: actual_package,
                name: actual_name,
            }) if actual_package == package && actual_name == name
        )
        .then(|| operation.results.first().map(|(value, _)| *value))
        .flatten()
    })?;
    let closure = block.ops.iter().find_map(|operation| {
        matches!(&operation.kind, OpKind::LoadField { object, field: 1 } if *object == symbol)
            .then(|| operation.results.first().map(|(value, _)| *value))
            .flatten()
    })?;
    block.ops.iter().find(|operation| {
        let OpKind::CallClosure {
            closure: actual_closure,
            named_symbol,
            ..
        } = &operation.kind
        else {
            return false;
        };
        *actual_closure == closure
            && named_symbol.as_ref().is_none_or(|actual_symbol| {
                matches!(
                    constant_for_value(function, *actual_symbol),
                    Some(Constant::Symbol {
                        package: actual_package,
                        name: actual_name,
                    }) if actual_package == package && actual_name == name
                )
            })
    })
}

fn named_call_result(function: &Function, package: &str, name: &str) -> Option<ValueId> {
    function.blocks.iter().find_map(|block| {
        named_call_in_block(function, block.id, package, name)?
            .results
            .first()
            .map(|(value, _)| *value)
    })
}

fn named_call_arguments<'a>(
    function: &'a Function,
    package: &str,
    name: &str,
) -> Option<&'a [ValueId]> {
    function.blocks.iter().find_map(|block| {
        let OpKind::CallClosure { args, .. } =
            &named_call_in_block(function, block.id, package, name)?.kind
        else {
            return None;
        };
        Some(args.as_slice())
    })
}

#[path = "lowering_semantic_edges/cross_function_exits.rs"]
mod cross_function_exits;
#[path = "lowering_semantic_edges/handlers_cleanup.rs"]
mod handlers_cleanup;
#[path = "lowering_semantic_edges/lambda_parameters.rs"]
mod lambda_parameters;
#[path = "lowering_semantic_edges/literal_shapes.rs"]
mod literal_shapes;
#[path = "lowering_semantic_edges/multiple_values.rs"]
mod multiple_values;
#[path = "lowering_semantic_edges/typed_errors.rs"]
mod typed_errors;
#[path = "lowering_semantic_edges/unbound_symbol.rs"]
mod unbound_symbol;
