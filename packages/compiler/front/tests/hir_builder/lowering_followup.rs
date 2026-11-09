use ncl_compiler_front::{
    Expr, LambdaExpr, LambdaList, LetBinding, Literal, LocalFunction, OptionalParam, ParamName,
    SymbolRef,
};
use ncl_hir::lower::LowerError;
use ncl_hir::{HirForm, NodeId, NodeKind, VariableTarget};
use ncl_ir::{Compare, Constant, OpKind, Terminator};
use ncl_object::Word;

use super::common::{TestResult, context, expand_build, lower_both_and_verify};

#[test]
fn mutable_lexical_capture_shares_a_value_cell_between_closures_and_parent() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(110);
    let value = fixture.user("VALUE");
    let binding = fixture.list(&[value, Word::fixnum(0)]);
    let bindings = fixture.list(&[binding]);
    let lambda_list = fixture.list(&[]);
    let assignment = fixture.form("SETQ", &[value, Word::fixnum(1)]);
    let lambda = fixture.form("LAMBDA", &[lambda_list, assignment, value]);
    let call = fixture.form("FUNCALL", &[lambda]);
    let input = fixture.form("LET", &[bindings, call, value]);
    let source = "(let ((value 0))\n  (funcall (lambda () (setq value 1) value))\n  value)";
    let (expr, form) = expand_build(&mut builder, &mut fixture, id, input, source)?;

    let binding_id = form.nodes().iter().find_map(|(_, node)| match &node.kind {
        NodeKind::Let { bindings, .. } => bindings.first().map(|binding| binding.binding),
        _ => None,
    });
    let binding_id = binding_id.ok_or_else(|| std::io::Error::other("LET binding is missing"))?;
    let binding_info = form
        .bindings()
        .binding(binding_id)
        .ok_or_else(|| std::io::Error::other("LET binding metadata is missing"))?;
    assert!(!binding_info.writes().is_empty());
    assert!(form.nodes().iter().any(|(_, node)| matches!(
        &node.kind,
        NodeKind::Assignment {
            target: VariableTarget::Lexical(target),
            ..
        } if *target == binding_id
    )));

    let (lowered, _) = lower_both_and_verify(&builder, &form, &expr)?;
    assert!(lowered.entry.blocks.iter().any(|block| {
        block
            .ops
            .iter()
            .any(|operation| matches!(&operation.kind, OpKind::MakeValueCell { .. }))
    }));
    let closure_captures = lowered
        .entry
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::MakeClosure { captures, .. } => Some(captures.len()),
            _ => None,
        });
    assert_eq!(closure_captures, Some(1));

    let closure = lowered
        .nested
        .first()
        .ok_or_else(|| std::io::Error::other("capturing lambda MIR is missing"))?;
    let captured_cell = closure
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::LoadCapture { index: 0 } => operation.results.first().map(|(value, _)| *value),
            _ => None,
        })
        .ok_or_else(|| std::io::Error::other("captured value cell is missing"))?;
    assert!(closure.blocks.iter().flat_map(|block| &block.ops).any(|operation| {
        matches!(
            &operation.kind,
            OpKind::StoreField {
                object,
                field: 0,
                value,
            } if *object == captured_cell
                && super::common::constant_for_value(closure, *value) == Some(&Constant::Fixnum(1))
        )
    }));
    assert!(
        closure
            .blocks
            .iter()
            .flat_map(|block| &block.ops)
            .any(|operation| {
                matches!(
                    &operation.kind,
                    OpKind::LoadField { object, field: 0 } if *object == captured_cell
                )
            })
    );

    // CLHS lexical closures retain the binding they close over; SETQ updates that binding.
    // CLHS HyperSpec Body/03_ad
    // CLHS HyperSpec Body/s_setq
    Ok(())
}

#[test]
fn global_and_special_unbound_reads_branch_to_the_unbound_variable_helper() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(111);
    let dynamic = fixture.user("*DYNAMIC-VALUE*");
    let special_head = fixture.cl("SPECIAL");
    let special = fixture.list(&[special_head, dynamic]);
    let declaration = fixture.form("DECLARE", &[special]);
    let global = fixture.user("GLOBAL-VALUE");
    let body = fixture.form("PROGN", &[dynamic, global]);
    let input = fixture.form("LOCALLY", &[declaration, body]);
    let source =
        "(locally (declare (special *dynamic-value*))\n  (progn *dynamic-value* global-value))";
    let (expr, form) = expand_build(&mut builder, &mut fixture, id, input, source)?;

    let mut global_reads = 0;
    let mut special_reads = 0;
    for (_, node) in form.nodes().iter() {
        match &node.kind {
            NodeKind::VariableReference {
                target: VariableTarget::Global(_),
            } => global_reads += 1,
            NodeKind::VariableReference {
                target: VariableTarget::Special(_),
            } => special_reads += 1,
            _ => {}
        }
    }
    assert_eq!(global_reads, 1);
    assert_eq!(special_reads, 1);

    let (lowered, _) = lower_both_and_verify(&builder, &form, &expr)?;
    let operations = lowered.entry.blocks.iter().flat_map(|block| &block.ops);
    let unbound_checks = operations
        .clone()
        .filter(|operation| {
            matches!(
                &operation.kind,
                OpKind::Compare {
                    op: Compare::Eq,
                    left,
                    right,
                } if super::common::constant_for_value(&lowered.entry, *left) == Some(&Constant::Unbound)
                    || super::common::constant_for_value(&lowered.entry, *right) == Some(&Constant::Unbound)
            )
        })
        .count();
    let unbound_helper_calls = operations
        .filter(|operation| {
            matches!(
                &operation.kind,
                OpKind::CallClosure {
                    named_symbol: Some(helper),
                    ..
                } if matches!(
                    super::common::constant_for_value(&lowered.entry, *helper),
                    Some(Constant::Symbol { package, name })
                        if package == "NCL-EXT" && name == "BOUND-SYMBOL-VALUE"
                )
            )
        })
        .count();
    let unbound_branches = lowered
        .entry
        .blocks
        .iter()
        .filter(|block| matches!(&block.terminator, Terminator::Branch { .. }))
        .count();

    assert_eq!(unbound_checks, 2);
    assert_eq!(unbound_helper_calls, 2);
    assert_eq!(unbound_branches, 2);

    // CLHS specifies that reading an unbound variable signals UNBOUND-VARIABLE.
    // CLHS HyperSpec Body/03_abaa
    // CLHS HyperSpec Body/e_unbo_1
    Ok(())
}

#[test]
fn nonliteral_load_time_value_fails_closed_during_hir_lowering() -> TestResult<()> {
    let (id, mut builder, mut fixture) = context(112);
    let addition = fixture.form("+", &[Word::fixnum(1), Word::fixnum(2)]);
    let input = fixture.form("LOAD-TIME-VALUE", &[addition]);
    let source = "(load-time-value (+ 1 2))";
    let (_, form) = expand_build(&mut builder, &mut fixture, id, input, source)?;

    let (load_time_value, form_node) = form
        .nodes()
        .iter()
        .find(|(_, node)| matches!(&node.kind, NodeKind::LoadTimeValue { .. }))
        .ok_or_else(|| std::io::Error::other("LOAD-TIME-VALUE HIR node is missing"))?;
    let load_time_value = NodeId::try_from_index(id, load_time_value)?;
    let NodeKind::LoadTimeValue {
        form: runtime_form,
        read_only: false,
    } = &form_node.kind
    else {
        return Err(
            std::io::Error::other("LOAD-TIME-VALUE did not retain its default mode").into(),
        );
    };
    assert!(matches!(
        form.nodes().get(*runtime_form).map(|node| &node.kind),
        Some(NodeKind::Call { .. })
    ));

    let verified = form.verify(builder.symbols())?;
    let Err(error) = ncl_hir::lower::lower(&verified) else {
        return Err(std::io::Error::other(
            "runtime LOAD-TIME-VALUE must not be lowered as an ordinary call",
        )
        .into());
    };
    assert_eq!(
        error,
        LowerError::Unrepresentable {
            node: load_time_value,
            operation: "load-time-value-with-runtime-form",
        }
    );

    // CLHS LOAD-TIME-VALUE evaluates its form at compile time or load time, which this MIR bridge cannot model.
    // CLHS HyperSpec Body/s_ld_tim
    Ok(())
}

fn user_symbol(name: impl Into<String>) -> SymbolRef {
    SymbolRef::interned("COMMON-LISP-USER", name)
}

fn named_parameters(prefix: &str, count: usize) -> Vec<SymbolRef> {
    (0..count)
        .map(|index| user_symbol(format!("{prefix}-{index}")))
        .collect()
}

fn lambda_list(required: &[SymbolRef], optional: &[SymbolRef]) -> LambdaList {
    let mut list = LambdaList::new();
    list.required = required.iter().cloned().map(ParamName::Symbol).collect();
    list.optional = optional
        .iter()
        .cloned()
        .map(|name| OptionalParam {
            name: ParamName::Symbol(name),
            default: None,
            supplied_p: None,
        })
        .collect();
    list
}

const fn lambda_expr(lambda_list: LambdaList, body: Vec<Expr>) -> LambdaExpr {
    LambdaExpr {
        lambda_list,
        declarations: Vec::new(),
        docstring: None,
        body,
    }
}

fn lambda_source(required: &[SymbolRef], optional: &[SymbolRef], body: &str) -> String {
    let mut parameters = required
        .iter()
        .map(|name| name.name.to_ascii_lowercase())
        .collect::<Vec<_>>();
    if !optional.is_empty() {
        parameters.push("&optional".to_owned());
        parameters.extend(optional.iter().map(|name| name.name.to_ascii_lowercase()));
    }
    format!("(lambda ({}) {body})", parameters.join(" "))
}

fn node_id(form: &HirForm, matches: impl Fn(&NodeKind) -> bool) -> TestResult<NodeId> {
    let index = form
        .nodes()
        .iter()
        .find_map(|(index, node)| matches(&node.kind).then_some(index))
        .ok_or_else(|| std::io::Error::other("expected HIR node is missing"))?;
    Ok(NodeId::try_from_index(form.id(), index)?)
}

fn capture_form(count: usize) -> (Expr, String) {
    let names = named_parameters("CAPTURE", count);
    let bindings = names
        .iter()
        .cloned()
        .map(|name| LetBinding {
            name,
            value: Some(Expr::Constant(Literal::fixnum(0))),
        })
        .collect::<Vec<_>>();
    let references = names
        .iter()
        .cloned()
        .map(Expr::Variable)
        .collect::<Vec<_>>();
    let source_bindings = names
        .iter()
        .map(|name| format!("({} 0)", name.name.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join(" ");
    let source_references = names
        .iter()
        .map(|name| name.name.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let lambda = Expr::Lambda(Box::new(lambda_expr(
        LambdaList::new(),
        vec![Expr::Progn(references)],
    )));
    (
        Expr::Let {
            sequential: false,
            bindings,
            declarations: Vec::new(),
            body: vec![lambda],
        },
        format!("(let ({source_bindings}) (lambda () (progn {source_references})))"),
    )
}

#[test]
fn lambda_uses_all_255_mir_argument_slots() -> TestResult<()> {
    let (id, mut builder, _) = context(200);
    let required = named_parameters("REQUIRED", 255);
    let last = required
        .last()
        .cloned()
        .ok_or_else(|| std::io::Error::other("required parameter list is empty"))?;
    let expr = Expr::Lambda(Box::new(lambda_expr(
        lambda_list(&required, &[]),
        vec![Expr::Variable(last)],
    )));
    let source = lambda_source(&required, &[], "required-254");
    let form = super::common::build(&mut builder, id, &expr, &source)?;
    let verified = form.verify(builder.symbols())?;
    let lowered = ncl_hir::lower::lower(&verified)?;
    let function = lowered
        .nested
        .first()
        .ok_or_else(|| std::io::Error::other("lambda MIR function is missing"))?;

    assert_eq!(function.params.len(), 256);
    assert!(
        function
            .blocks
            .iter()
            .flat_map(|block| &block.ops)
            .any(|operation| { matches!(&operation.kind, OpKind::LoadArg { index: 255 }) })
    );

    // CLHS makes this exclusive parameter limit implementation-dependent, with a minimum of 50.
    // NCL's current MIR uses u8 argument slots, with argc occupying slot 0.
    // CLHS HyperSpec Body/v_lamb_1
    Ok(())
}

#[test]
fn lambda_parameter_overflow_includes_optional_parameters() -> TestResult<()> {
    let (id, mut builder, _) = context(201);
    let required = named_parameters("REQUIRED", 1);
    let optional = named_parameters("OPTIONAL", 255);
    let expr = Expr::Lambda(Box::new(lambda_expr(
        lambda_list(&required, &optional),
        vec![Expr::Variable(required[0].clone())],
    )));
    let source = lambda_source(&required, &optional, "required-0");
    let form = super::common::build(&mut builder, id, &expr, &source)?;
    let lambda_node = node_id(&form, |kind| matches!(kind, NodeKind::Lambda { .. }))?;

    let verified = form.verify(builder.symbols())?;
    let Err(error) = ncl_hir::lower::lower(&verified) else {
        return Err(std::io::Error::other("256 fixed parameters must fail lowering").into());
    };
    assert_eq!(
        error,
        LowerError::TooManyParameters {
            node: lambda_node,
            count: 256,
        }
    );
    Ok(())
}

#[test]
fn local_function_parameter_overflow_reports_its_definition_group() -> TestResult<()> {
    let (id, mut builder, _) = context(202);
    let required = named_parameters("REQUIRED", 256);
    let definition = LocalFunction {
        name: user_symbol("WIDE-LOCAL"),
        lambda: lambda_expr(
            lambda_list(&required, &[]),
            vec![Expr::Constant(Literal::Nil)],
        ),
    };
    let expr = Expr::Flet {
        definitions: vec![definition],
        declarations: Vec::new(),
        body: vec![Expr::Constant(Literal::Nil)],
    };
    let source = format!(
        "(flet ((wide-local ({}) nil)) nil)",
        required
            .iter()
            .map(|name| name.name.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ")
    );
    let form = super::common::build(&mut builder, id, &expr, &source)?;
    let group_node = node_id(&form, |kind| {
        matches!(kind, NodeKind::LocalFunctions { .. })
    })?;

    let verified = form.verify(builder.symbols())?;
    let Err(error) = ncl_hir::lower::lower(&verified) else {
        return Err(std::io::Error::other("wide local function must fail lowering").into());
    };
    assert_eq!(
        error,
        LowerError::TooManyParameters {
            node: group_node,
            count: 256,
        }
    );
    Ok(())
}

#[test]
fn closure_uses_all_255_capture_slots() -> TestResult<()> {
    let (id, mut builder, _) = context(203);
    let (expr, source) = capture_form(255);
    let form = super::common::build(&mut builder, id, &expr, &source)?;
    let verified = form.verify(builder.symbols())?;
    let lowered = ncl_hir::lower::lower(&verified)?;
    let capture_count = lowered
        .entry
        .blocks
        .iter()
        .flat_map(|block| &block.ops)
        .find_map(|operation| match &operation.kind {
            OpKind::MakeClosure { captures, .. } => Some(captures.len()),
            _ => None,
        });

    assert_eq!(capture_count, Some(255));
    assert!(lowered.nested.iter().any(|function| {
        function
            .blocks
            .iter()
            .flat_map(|block| &block.ops)
            .any(|operation| matches!(&operation.kind, OpKind::LoadCapture { index: 254 }))
    }));
    // This cap follows NCL's u8 capture index representation; CLHS does not prescribe closure slots.
    Ok(())
}

#[test]
fn closure_capture_overflow_is_a_typed_lowering_error() -> TestResult<()> {
    let (id, mut builder, _) = context(204);
    let (expr, source) = capture_form(256);
    let form = super::common::build(&mut builder, id, &expr, &source)?;
    let lambda_node = node_id(&form, |kind| matches!(kind, NodeKind::Lambda { .. }))?;

    let verified = form.verify(builder.symbols())?;
    let Err(error) = ncl_hir::lower::lower(&verified) else {
        return Err(std::io::Error::other("256 closure captures must fail lowering").into());
    };
    assert_eq!(
        error,
        LowerError::TooManyCaptures {
            node: lambda_node,
            count: 256,
        }
    );
    Ok(())
}
