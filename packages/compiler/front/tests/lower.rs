//! One test per lowering rule in `compiler-pipeline.org` ("front end の lowering
//! 規則"), each asserting that every generated function passes `ncl_ir::verify`.
#![expect(
    clippy::expect_used,
    reason = "Integration tests use expect to identify the lowering rule whose valid fixture failed."
)]

#[path = "support/forms.rs"]
mod forms;

use forms::Fixture;

use ncl_arrays::{ArrayOptions, array_row_major_set, make_array};
use ncl_compiler_front::{
    Expr, FormExpander, Literal, LowerError, MacroRegistry, SymbolRef, lower_toplevel,
    lower_toplevel_for_eval,
};
use ncl_ir::{
    ArrayElementType, Compare, Constant, Function, HandlerKind, OpKind,
    SpecializedArrayElementType, StructureKind, Terminator, verify,
};
use ncl_object::{
    ArrayElementType as ObjectArrayElementType, Word, make_double, make_specialized_array,
};

/// Fail with the function's text form when it does not verify.
fn assert_verifies(function: &Function) {
    if let Err(errors) = verify(function) {
        panic!("{} does not verify: {errors:?}\n{function}", function.name);
    }
}

/// Whether any operation in the function matches the predicate.
fn any_op(function: &Function, predicate: impl Fn(&OpKind) -> bool) -> bool {
    function
        .blocks
        .iter()
        .any(|block| block.ops.iter().any(|op| predicate(&op.kind)))
}

/// Whether any terminator in the function matches the predicate.
fn any_terminator(function: &Function, predicate: impl Fn(&Terminator) -> bool) -> bool {
    function
        .blocks
        .iter()
        .any(|block| predicate(&block.terminator))
}

fn literal_array_descriptor(function: &Function) -> &Constant {
    let value = function
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::LiteralObject { value, .. } => Some(*value),
            _ => None,
        })
        .expect("array literal identity descriptor");
    function
        .constants
        .get(usize::try_from(value.0).expect("constant index"))
        .expect("array structure descriptor")
}

#[test]
fn eval_lowering_publishes_single_value_defaults_in_nested_functions() {
    let mut fx = Fixture::new();
    let lambda_symbol = fx.cl("LAMBDA");
    let lambda = fx.list(&[lambda_symbol, Word::NIL, Word::fixnum(17)]);
    let expr = fx.expand(lambda).expect("expand lambda");

    let ordinary = lower_toplevel(&expr).expect("ordinary lower");
    let eval = lower_toplevel_for_eval(&expr, 0).expect("EVAL lower");

    let is_value_default =
        |kind: &OpKind| matches!(kind, OpKind::SetMultipleValues { values } if values.len() == 1);
    assert!(
        !any_op(&ordinary.entry, is_value_default),
        "ordinary lowering does not publish EVAL return state"
    );
    assert!(any_op(&eval.entry, is_value_default));
    assert_eq!(eval.nested.len(), 1);
    assert!(any_op(&eval.nested[0], is_value_default));
}

#[test]
fn lowering_below_the_stack_limit_fails() {
    let mut fx = Fixture::new();
    let car = fx.user("pair");
    let form = fx.form("CAR", &[car]);
    let expr = fx.expand(form).expect("expand");

    let error = lower_toplevel_for_eval(&expr, usize::MAX).expect_err("no stack left");

    assert!(matches!(error, LowerError::ControlStackExhausted));
    assert_eq!(error.to_string(), "control stack exhausted");
}

#[test]
fn lowers_car_and_cdr_to_checked_primitives() {
    for (name, expected) in [("CAR", ncl_ir::Prim::Car), ("CDR", ncl_ir::Prim::Cdr)] {
        let mut fx = Fixture::new();
        let argument = fx.user("pair");
        let form = fx.form(name, &[argument]);
        let expr = fx.expand(form).expect("expand cons accessor");
        let lowered = lower_toplevel(&expr).expect("lower cons accessor");
        assert_verifies(&lowered.entry);

        let args = lowered
            .entry
            .blocks
            .iter()
            .flat_map(|block| &block.ops)
            .find_map(|op| match &op.kind {
                OpKind::Prim { op, args, .. } if *op == expected => Some(args),
                _ => None,
            });
        assert_eq!(args.map(Vec::len), Some(1), "{name} primitive operand");
    }
}

#[test]
fn lowers_a_held_general_array_form_to_the_array_itself() {
    let mut fx = Fixture::new();
    let array = make_array(
        &mut fx.ctx,
        &fx.runtime,
        &[2, 1],
        ArrayOptions {
            element_type: ObjectArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .expect("array allocation");

    let registry = MacroRegistry::new();
    let mut expander = FormExpander::new(&mut fx.ctx, &fx.runtime, &registry);
    expander.hold_constants();
    let expr = expander.expand(array).expect("expand array literal");
    let lowered = lower_toplevel(&expr).expect("lower array literal");
    assert_verifies(&lowered.entry);

    assert!(
        matches!(
            lowered.entry.constants.as_slice(),
            [Constant::HeldObject { .. }]
        ),
        "the array is not rebuilt from its parts: {:?}",
        lowered.entry.constants
    );
}

#[test]
fn lowers_general_array_literal_with_shape_type_and_identity() {
    let mut fx = Fixture::new();
    let array = make_array(
        &mut fx.ctx,
        &fx.runtime,
        &[2, 1],
        ArrayOptions {
            element_type: ObjectArrayElementType::T,
            initial_element: Word::NIL,
            adjustable: false,
            fill_pointer: None,
            displaced_to: None,
            displaced_index_offset: 0,
        },
    )
    .expect("array allocation");
    array_row_major_set(&mut fx.ctx, array, 0, Word::fixnum(7)).expect("first array element");
    array_row_major_set(&mut fx.ctx, array, 1, Word::fixnum(8)).expect("second array element");

    let expr = fx.expand(array).expect("expand array literal");
    let lowered = lower_toplevel(&expr).expect("lower array literal");
    assert_verifies(&lowered.entry);

    let literal_object = lowered
        .entry
        .constants
        .iter()
        .find_map(|constant| match constant {
            Constant::LiteralObject { identity, value } => Some((*identity, *value)),
            _ => None,
        })
        .expect("array literal identity descriptor");
    let descriptor = lowered
        .entry
        .constants
        .get(usize::try_from(literal_object.1.0).expect("constant index"))
        .expect("array structure descriptor");
    match descriptor {
        Constant::Structure {
            kind:
                StructureKind::Array {
                    dimensions,
                    element_type,
                },
            elements,
        } => {
            assert_eq!(dimensions, &[2, 1]);
            assert_eq!(*element_type, ArrayElementType::T);
            assert_eq!(elements.len(), 2);
        }
        other => panic!("expected array structure descriptor, found {other:?}"),
    }
}

#[test]
fn lowers_general_array_element_type_mappings() {
    let mut fx = Fixture::new();
    let float = make_double(&mut fx.ctx, &fx.runtime, 1.25)
        .expect("double allocation")
        .as_word();
    let cases = [
        (
            ObjectArrayElementType::T,
            ArrayElementType::T,
            Word::fixnum(7),
            Constant::Fixnum(7),
        ),
        (
            ObjectArrayElementType::Bit,
            ArrayElementType::Bit,
            Word::fixnum(1),
            Constant::Fixnum(1),
        ),
        (
            ObjectArrayElementType::Character,
            ArrayElementType::Character,
            Word::character(u32::from(b'A')),
            Constant::Character(u32::from(b'A')),
        ),
        (
            ObjectArrayElementType::BaseChar,
            ArrayElementType::BaseChar,
            Word::character(u32::from(b'A')),
            Constant::Character(u32::from(b'A')),
        ),
        (
            ObjectArrayElementType::Fixnum,
            ArrayElementType::Fixnum,
            Word::fixnum(7),
            Constant::Fixnum(7),
        ),
        (
            ObjectArrayElementType::Signed,
            ArrayElementType::Signed,
            Word::fixnum(-7),
            Constant::Fixnum(-7),
        ),
        (
            ObjectArrayElementType::Unsigned,
            ArrayElementType::Unsigned,
            Word::fixnum(7),
            Constant::Fixnum(7),
        ),
        (
            ObjectArrayElementType::SingleFloat,
            ArrayElementType::SingleFloat,
            float,
            Constant::DoubleFloat(1.25),
        ),
        (
            ObjectArrayElementType::DoubleFloat,
            ArrayElementType::DoubleFloat,
            float,
            Constant::DoubleFloat(1.25),
        ),
    ];

    for (object_type, ir_type, initial_element, expected_element) in cases {
        let array = make_array(
            &mut fx.ctx,
            &fx.runtime,
            &[1],
            ArrayOptions {
                element_type: object_type,
                initial_element,
                adjustable: false,
                fill_pointer: None,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )
        .expect("array allocation");
        let expr = fx.expand(array).expect("expand array literal");
        let lowered = lower_toplevel(&expr).expect("lower array literal");
        assert_verifies(&lowered.entry);

        match literal_array_descriptor(&lowered.entry) {
            Constant::Structure {
                kind:
                    StructureKind::Array {
                        dimensions,
                        element_type,
                    },
                elements,
            } => {
                assert_eq!(dimensions, &[1]);
                assert_eq!(*element_type, ir_type);
                assert_eq!(elements.len(), 1);
                let element = &lowered.entry.constants
                    [usize::try_from(elements[0].0).expect("constant index")];
                assert_eq!(element, &expected_element);
            }
            other => panic!("expected array descriptor, found {other:?}"),
        }
    }
}

#[test]
fn lowers_specialized_array_element_type_mappings() {
    let mut fx = Fixture::new();
    let float = make_double(&mut fx.ctx, &fx.runtime, 1.25)
        .expect("double allocation")
        .as_word();
    let cases = [
        (
            ObjectArrayElementType::Bit,
            SpecializedArrayElementType::Bit,
            Word::fixnum(1),
            Constant::Fixnum(1),
        ),
        (
            ObjectArrayElementType::Character,
            SpecializedArrayElementType::Character,
            Word::character(u32::from(b'A')),
            Constant::Character(u32::from(b'A')),
        ),
        (
            ObjectArrayElementType::BaseChar,
            SpecializedArrayElementType::BaseChar,
            Word::character(u32::from(b'A')),
            Constant::Character(u32::from(b'A')),
        ),
        (
            ObjectArrayElementType::Fixnum,
            SpecializedArrayElementType::Fixnum,
            Word::fixnum(7),
            Constant::Fixnum(7),
        ),
        (
            ObjectArrayElementType::Signed,
            SpecializedArrayElementType::Signed,
            Word::fixnum(-7),
            Constant::Fixnum(-7),
        ),
        (
            ObjectArrayElementType::Unsigned,
            SpecializedArrayElementType::Unsigned,
            Word::fixnum(7),
            Constant::Fixnum(7),
        ),
        (
            ObjectArrayElementType::SingleFloat,
            SpecializedArrayElementType::SingleFloat,
            float,
            Constant::DoubleFloat(1.25),
        ),
        (
            ObjectArrayElementType::DoubleFloat,
            SpecializedArrayElementType::DoubleFloat,
            float,
            Constant::DoubleFloat(1.25),
        ),
    ];

    for (object_type, ir_type, element, expected_element) in cases {
        let array = make_specialized_array(&mut fx.ctx, &fx.runtime, object_type, &[element])
            .expect("specialized array allocation");
        let expr = fx.expand(array).expect("expand specialized array literal");
        let lowered = lower_toplevel(&expr).expect("lower specialized array literal");
        assert_verifies(&lowered.entry);

        match literal_array_descriptor(&lowered.entry) {
            Constant::Structure {
                kind: StructureKind::SpecializedArray { element_type },
                elements,
            } => {
                assert_eq!(*element_type, ir_type);
                assert_eq!(elements.len(), 1);
                let element = &lowered.entry.constants
                    [usize::try_from(elements[0].0).expect("constant index")];
                assert_eq!(element, &expected_element);
            }
            other => panic!("expected specialized array descriptor, found {other:?}"),
        }
    }

    let unsupported = Expr::Constant(Literal::SpecializedArray {
        identity: 0,
        element_type: ObjectArrayElementType::T,
        elements: Vec::new(),
    });
    assert!(matches!(
        lower_toplevel(&unsupported),
        Err(LowerError::Unsupported {
            form: "specialized array with element type T"
        })
    ));
}

/// Rule: a variable captured and assigned by two closures is boxed in one cell.
#[test]
fn boxes_a_variable_captured_and_assigned_by_two_lambdas() {
    let mut fx = Fixture::new();
    let x = fx.user("X");
    let let_symbol = fx.cl("LET");
    let lambda_symbol = fx.cl("LAMBDA");
    let function_symbol = fx.cl("FUNCTION");
    let setq_symbol = fx.cl("SETQ");
    let funcall_symbol = fx.cl("FUNCALL");

    let binding = fx.list(&[x, Word::NIL]);
    let bindings = fx.list(&[binding]);
    let setq_one = fx.list(&[setq_symbol, x, Word::NIL]);
    let lambda_one = fx.list(&[lambda_symbol, Word::NIL, setq_one]);
    let designator_one = fx.list(&[function_symbol, lambda_one]);
    let call_one = fx.list(&[funcall_symbol, designator_one]);
    let setq_two = fx.list(&[setq_symbol, x, Word::NIL]);
    let lambda_two = fx.list(&[lambda_symbol, Word::NIL, setq_two]);
    let designator_two = fx.list(&[function_symbol, lambda_two]);
    let call_two = fx.list(&[funcall_symbol, designator_two]);
    let form = fx.list(&[let_symbol, bindings, call_one, call_two, x]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    assert_eq!(lowered.nested.len(), 2, "one function per lambda");
    assert!(
        any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::MakeValueCell { .. }
        )),
        "the shared variable is boxed in a one-word cell"
    );
    for nested in &lowered.nested {
        assert_verifies(nested);
        assert!(
            any_op(nested, |kind| matches!(
                kind,
                OpKind::StoreField { field: 0, .. }
            )),
            "each closure writes the shared cell"
        );
    }
}

/// Rule: a non-escaping `block`/`tagbody` lowers to `Jump`, not a handler region.
#[test]
fn lowers_a_non_escaping_block_and_tagbody_to_jump() {
    let mut fx = Fixture::new();
    let block_symbol = fx.cl("BLOCK");
    let return_symbol = fx.cl("RETURN-FROM");
    let tagbody_symbol = fx.cl("TAGBODY");
    let go_symbol = fx.cl("GO");
    let name = fx.user("B");

    let returned = fx.list(&[return_symbol, name, Word::NIL]);
    let block = fx.list(&[block_symbol, name, returned]);
    let expr = fx.expand(block).expect("expand block");
    let lowered = lower_toplevel(&expr).expect("lower block");
    assert_verifies(&lowered.entry);
    assert!(
        any_terminator(&lowered.entry, |term| matches!(
            term,
            Terminator::Jump { .. }
        )),
        "return-from becomes a Jump"
    );
    assert!(
        lowered.entry.handler_regions.is_empty(),
        "a non-escaping block needs no handler region"
    );

    let tag = fx.user("END");
    let go = fx.list(&[go_symbol, tag]);
    let tagbody = fx.list(&[tagbody_symbol, go, tag, Word::NIL]);
    let expr = fx.expand(tagbody).expect("expand tagbody");
    let lowered = lower_toplevel(&expr).expect("lower tagbody");
    assert_verifies(&lowered.entry);
    assert!(
        any_terminator(&lowered.entry, |term| matches!(
            term,
            Terminator::Jump { .. }
        )),
        "go becomes a Jump"
    );
    assert!(lowered.entry.handler_regions.is_empty());
}

/// Rule: a LET initializer that exits an enclosing block skips the LET body.
#[test]
fn let_initializer_return_from_escaping_block_verifies() {
    let mut fx = Fixture::new();
    let failure = fx.user("FAILURE");
    let tag = fx.user("TAG");
    let handler = fx.user("HANDLER");
    let value = fx.user("VALUE");

    let assign_failure = fx.form("SETQ", &[failure, Word::NIL]);
    let handler_return = fx.form("RETURN-FROM", &[tag, assign_failure]);
    let lambda = fx.form("LAMBDA", &[Word::NIL, handler_return]);
    let handler_function = fx.form("FUNCTION", &[lambda]);
    let handler_binding = fx.list(&[handler, handler_function]);
    let handler_bindings = fx.list(&[handler_binding]);

    let return_value = fx.form("RETURN-FROM", &[tag, Word::NIL]);
    let value_binding = fx.list(&[value, return_value]);
    let value_bindings = fx.list(&[value_binding]);
    let body = fx.form("PROGN", &[Word::NIL, value]);
    let value_let = fx.form("LET", &[value_bindings, body]);
    let handler_let = fx.form("LET", &[handler_bindings, value_let]);
    let block = fx.form("BLOCK", &[tag, handler_let]);
    let failure_binding = fx.list(&[failure, Word::NIL]);
    let failure_bindings = fx.list(&[failure_binding]);
    let form = fx.form("LET", &[failure_bindings, block]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_eq!(lowered.nested.len(), 1, "the handler lambda is lowered");
    assert!(!lowered.entry.handler_regions.is_empty());
    assert_verifies(&lowered.entry);
    for nested in &lowered.nested {
        assert_verifies(nested);
    }
}

// TAGBODY loop entries and GO must carry captured cells rebound by escaping control.
#[test]
fn tagbody_loop_go_preserves_captured_cell() {
    let mut fx = Fixture::new();
    let exit_p = fx.user("EXIT-P");
    let failure = fx.user("FAILURE");
    let condition = fx.user("CONDITION");
    let condition_parameter = fx.user("CONDITION-PARAMETER");
    let handler_tag = fx.user("HANDLER-TAG");
    let token = fx.user("HANDLER-TOKEN");
    let result = fx.user("HANDLER-RESULT");
    let loop_tag = fx.user("LOOP");
    let end_tag = fx.user("END");
    let push_handler = fx.intern("NCL-EXT", "PUSH-HANDLER");
    let pop_handler = fx.intern("NCL-EXT", "POP-HANDLER");

    let condition_list = fx.list(&[condition_parameter]);
    let condition_value = fx.form("PRINC-TO-STRING", &[condition]);
    let assign_failure = fx.form("SETQ", &[failure, condition_value]);
    let condition_binding = fx.list(&[condition, condition_parameter]);
    let condition_bindings = fx.list(&[condition_binding]);
    let handler_body = fx.form("LET", &[condition_bindings, assign_failure]);
    let handler_return = fx.form("RETURN-FROM", &[handler_tag, handler_body]);
    let handler_lambda = fx.form("LAMBDA", &[condition_list, handler_return]);
    let handler_function = fx.form("FUNCTION", &[handler_lambda]);
    let error_type = fx.cl("ERROR");
    let quoted_error = fx.form("QUOTE", &[error_type]);
    let push = fx.list(&[push_handler, quoted_error, handler_function]);
    let token_binding = fx.list(&[token, push]);
    let token_bindings = fx.list(&[token_binding]);

    let protected_return = fx.form("RETURN-FROM", &[handler_tag, Word::NIL]);
    let result_binding = fx.list(&[result, protected_return]);
    let result_bindings = fx.list(&[result_binding]);
    let pop = fx.list(&[pop_handler, token]);
    let handler_bind_body = fx.form("PROGN", &[pop, result]);
    let prog1_expansion = fx.form("LET", &[result_bindings, handler_bind_body]);
    let handler_bind = fx.form("LET", &[token_bindings, prog1_expansion]);
    let handler_case = fx.form("BLOCK", &[handler_tag, handler_bind]);

    let go_end = fx.form("GO", &[end_tag]);
    let exit_test = fx.form("IF", &[exit_p, go_end]);
    let go_loop = fx.form("GO", &[loop_tag]);
    let tagbody = fx.form(
        "TAGBODY",
        &[loop_tag, exit_test, handler_case, go_loop, end_tag],
    );

    let failure_binding = fx.list(&[failure, Word::NIL]);
    let failure_bindings = fx.list(&[failure_binding]);
    let body = fx.form("LET*", &[failure_bindings, tagbody, failure]);
    let lambda_list = fx.list(&[exit_p]);
    let lambda = fx.form("LAMBDA", &[lambda_list, body]);

    let expr = fx.expand(lambda).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    for nested in &lowered.nested {
        assert_verifies(nested);
    }
}

// Post-macro shape of `UNLESS` around a captured assignment in `HANDLER-CASE`.
#[test]
fn if_merges_captured_cell_from_escaping_block() {
    let mut fx = Fixture::new();
    let failure = fx.user("FAILURE");
    let condition = fx.user("CONDITION");
    let condition_parameter = fx.user("CONDITION-PARAMETER");
    let handler_tag = fx.user("HANDLER-TAG");
    let token = fx.user("HANDLER-TOKEN");
    let result = fx.user("HANDLER-RESULT");
    let push_handler = fx.intern("NCL-EXT", "PUSH-HANDLER");
    let pop_handler = fx.intern("NCL-EXT", "POP-HANDLER");

    let condition_list = fx.list(&[condition_parameter]);
    let condition_value = fx.form("PRINC-TO-STRING", &[condition]);
    let assign_failure = fx.form("SETQ", &[failure, condition_value]);
    let condition_binding = fx.list(&[condition, condition_parameter]);
    let condition_bindings = fx.list(&[condition_binding]);
    let handler_body = fx.form("LET", &[condition_bindings, assign_failure]);
    let handler_return = fx.form("RETURN-FROM", &[handler_tag, handler_body]);
    let handler_lambda = fx.form("LAMBDA", &[condition_list, handler_return]);
    let handler_function = fx.form("FUNCTION", &[handler_lambda]);
    let error_type = fx.cl("ERROR");
    let quoted_error = fx.form("QUOTE", &[error_type]);
    let push = fx.list(&[push_handler, quoted_error, handler_function]);
    let token_binding = fx.list(&[token, push]);
    let token_bindings = fx.list(&[token_binding]);

    let protected_return = fx.form("RETURN-FROM", &[handler_tag, Word::NIL]);
    let result_binding = fx.list(&[result, protected_return]);
    let result_bindings = fx.list(&[result_binding]);
    let pop = fx.list(&[pop_handler, token]);
    let handler_bind_body = fx.form("PROGN", &[pop, result]);
    let prog1_expansion = fx.form("LET", &[result_bindings, handler_bind_body]);
    let handler_bind = fx.form("LET", &[token_bindings, prog1_expansion]);
    let handler_case = fx.form("BLOCK", &[handler_tag, handler_bind]);
    let not_failure = fx.form("NOT", &[failure]);
    let guarded_handler = fx.form("IF", &[not_failure, handler_case]);

    let failure_binding = fx.list(&[failure, Word::NIL]);
    let failure_bindings = fx.list(&[failure_binding]);
    let body = fx.form("LET*", &[failure_bindings, guarded_handler, failure]);
    let lambda = fx.form("LAMBDA", &[Word::NIL, body]);

    let expr = fx.expand(lambda).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    for nested in &lowered.nested {
        assert_verifies(nested);
    }
}

/// Rule: multiple-value forms use the existing indirect-call path and
/// `SetMultipleValues`; lowering must not emit an unimplemented adapter.
#[test]
fn lowers_multiple_value_forms_through_the_adapter() {
    let mut fx = Fixture::new();
    let prog1_symbol = fx.cl("MULTIPLE-VALUE-PROG1");
    let call_symbol = fx.cl("MULTIPLE-VALUE-CALL");
    let function_symbol = fx.cl("FUNCTION");

    let first = fx.form("FOO", &[]);
    let rest = fx.form("BAR", &[]);
    let prog1 = fx.list(&[prog1_symbol, first, rest]);
    let expr = fx.expand(prog1).expect("expand multiple-value-prog1");
    let lowered = lower_toplevel(&expr).expect("lower multiple-value-prog1");
    assert_verifies(&lowered.entry);
    assert!(
        any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::SetMultipleValues { .. }
        )),
        "the first form's values are recorded"
    );

    let list_name = fx.cl("LIST");
    let designator = fx.list(&[function_symbol, list_name]);
    let adapter = fx.list(&[call_symbol, designator, first, rest]);
    let expr = fx.expand(adapter).expect("expand multiple-value-call");
    let lowered = lower_toplevel(&expr).expect("lower multiple-value-call");
    assert_verifies(&lowered.entry);
    assert!(
        any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::CallClosure { args, .. } if args.len() == 4
        )),
        "multiple-value-call uses the list adapter closure ABI"
    );
    assert!(
        !any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::Builtin { name, .. } if name == "multiple-value-call"
        )),
        "multiple-value-call does not emit an unsupported builtin"
    );
}

#[test]
fn named_global_call_keeps_function_cell_value_across_safepoint() {
    let mut fx = Fixture::new();
    let list = fx.cl("LIST");
    let form = fx.list(&[list]);
    let expr = fx.expand(form).expect("expand direct named call");
    let lowered = lower_toplevel(&expr).expect("lower direct named call");

    assert_verifies(&lowered.entry);
    let ops = &lowered.entry.blocks[0].ops;
    let function_field =
        u32::try_from(ncl_object::symbol_offset::FUNCTION).expect("function field fits u32");
    let (load_index, symbol, callee) = ops
        .iter()
        .enumerate()
        .find_map(|(index, op)| match &op.kind {
            OpKind::LoadField { object, field } if *field == function_field => {
                Some((index, *object, op.results[0].0))
            }
            _ => None,
        })
        .expect("load LIST's function cell");
    let safepoint_index = ops
        .iter()
        .position(|op| matches!(op.kind, OpKind::Safepoint))
        .expect("named call safepoint");
    let (call_index, closure, named_symbol) = ops
        .iter()
        .enumerate()
        .find_map(|(index, op)| match &op.kind {
            OpKind::CallClosure {
                closure,
                named_symbol,
                ..
            } => Some((index, *closure, *named_symbol)),
            _ => None,
        })
        .expect("direct named closure call");

    assert!(load_index < safepoint_index && safepoint_index < call_index);
    assert_eq!(
        closure, callee,
        "call uses the value loaded before the safepoint"
    );
    assert_eq!(named_symbol, Some(symbol));
}

/// Rule: `&optional` lowers to a `LoadArg` and `argc` comparison and default block.
#[test]
fn lowers_an_optional_parameter_with_a_default_block() {
    let mut fx = Fixture::new();
    let lambda_symbol = fx.cl("LAMBDA");
    let optional = fx.cl("&OPTIONAL");
    let parameter = fx.user("A");
    let defaulted = fx.user("B");
    let optional_parameter = fx.list(&[defaulted, Word::NIL]);
    let lambda_list = fx.list(&[parameter, optional, optional_parameter]);
    let lambda = fx.list(&[lambda_symbol, lambda_list, defaulted]);
    let call = fx.list(&[lambda, Word::NIL]);

    let expr = fx.expand(call).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    assert_eq!(lowered.nested.len(), 1, "the lambda is one function");
    let lambda_function = &lowered.nested[0];
    assert_verifies(lambda_function);
    assert_eq!(
        lambda_function.params.len(),
        3,
        "argc, the required parameter, and the optional parameter"
    );
    assert!(
        any_terminator(lambda_function, |term| matches!(
            term,
            Terminator::Branch { .. }
        )),
        "the optional parameter branches on whether it was supplied"
    );
    assert!(
        any_op(lambda_function, |kind| matches!(
            kind,
            OpKind::Compare {
                op: Compare::Ge,
                ..
            }
        )),
        "the branch compares argc against the parameter position"
    );
    assert!(
        any_op(lambda_function, |kind| matches!(
            kind,
            OpKind::LoadArg { index: 2 }
        )),
        "the supplied value is loaded from its argument slot"
    );
}

#[test]
fn lowers_a_rest_parameter_through_the_runtime_prologue() {
    let mut fx = Fixture::new();
    let lambda = fx.cl("LAMBDA");
    let rest = fx.cl("&REST");
    let name = fx.user("ARGS");
    let lambda_list = fx.list(&[rest, name]);
    let lambda_form = fx.list(&[lambda, lambda_list, name]);
    let form = fx.list(&[lambda_form, Word::fixnum(1), Word::fixnum(2)]);

    let expr = fx.expand(form).expect("expand rest lambda");
    let lowered = lower_toplevel(&expr).expect("lower rest lambda");
    let lambda_function = &lowered.nested[0];
    assert_verifies(lambda_function);
    assert!(any_op(lambda_function, |kind| matches!(
        kind,
        OpKind::Builtin { name, args, .. } if name == "make-rest-list" && args.len() == 2
    )));
}

#[test]
fn lowers_key_parameters_with_defaults_and_supplied_p() {
    let mut fx = Fixture::new();
    let lambda = fx.cl("LAMBDA");
    let key = fx.cl("&KEY");
    let key_name = fx.keyword("VALUE");
    let value = fx.user("VALUE");
    let supplied = fx.user("VALUE-P");
    let key_pair = fx.list(&[key_name, value]);
    let key_spec = fx.list(&[key_pair, Word::fixnum(7), supplied]);
    let lambda_list = fx.list(&[key, key_spec]);
    let lambda_form = fx.list(&[lambda, lambda_list, value]);
    let form = fx.list(&[lambda_form]);

    let expr = fx.expand(form).expect("expand key lambda");
    let lowered = lower_toplevel(&expr).expect("lower key lambda");
    let lambda_function = &lowered.nested[0];
    assert_verifies(lambda_function);
    assert!(any_op(lambda_function, |kind| matches!(
        kind,
        OpKind::Builtin { name, .. } if name == "check-keywords"
    )));
    assert!(any_op(lambda_function, |kind| matches!(
        kind,
        OpKind::Builtin { name, .. } if name == "keyword-supplied-p"
    )));
    assert!(any_terminator(lambda_function, |term| matches!(
        term,
        Terminator::Branch { .. }
    )));
}

#[test]
fn lowers_lambda_to_function_entry_closure_and_closure_call() {
    let mut fx = Fixture::new();
    let lambda = fx.cl("LAMBDA");
    let argument = fx.user("X");
    let lambda_list = fx.list(&[argument]);
    let lambda_form = fx.list(&[lambda, lambda_list, argument]);
    let form = fx.list(&[lambda_form, Word::NIL]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    assert_eq!(lowered.nested.len(), 1);
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::MakeClosure { .. }
    )));
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::CallClosure { .. }
    )));
    assert!(
        lowered
            .entry
            .constants
            .iter()
            .any(|constant| matches!(constant, Constant::FunctionEntry(_)))
    );
    assert_verifies(&lowered.nested[0]);
}

#[test]
fn lowers_lambda_value_in_let_body() {
    let mut fx = Fixture::new();
    let let_symbol = fx.cl("LET");
    let lambda_symbol = fx.cl("LAMBDA");
    let funcall_symbol = fx.cl("FUNCALL");
    let y = fx.user("Y");
    let x = fx.user("X");
    let plus = fx.cl("+");

    let binding = fx.list(&[y, Word::fixnum(5)]);
    let lambda_list = fx.list(&[x]);
    let sum = fx.list(&[plus, x, y]);
    let lambda = fx.list(&[lambda_symbol, lambda_list, sum]);
    let bindings = fx.list(&[binding]);
    let let_form = fx.list(&[let_symbol, bindings, lambda]);
    let form = fx.list(&[funcall_symbol, let_form, Word::fixnum(10)]);

    let expr = fx.expand(form).expect("expand lambda value in let");
    let lowered = lower_toplevel(&expr).expect("lower lambda value in let");

    assert_verifies(&lowered.entry);
    assert_eq!(lowered.nested.len(), 1);
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::MakeClosure { captures, .. } if captures.len() == 1
    )));
    assert_verifies(&lowered.nested[0]);
}

#[test]
fn lowers_a_named_global_call_through_the_function_cell() {
    let mut fx = Fixture::new();
    let form = fx.form("GLOBAL-FUNCTION", &[Word::NIL]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::LoadField {
            field,
            ..
        } if *field == u32::try_from(ncl_object::symbol_offset::FUNCTION).unwrap_or_default()
    )));
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::CallClosure { .. }
    )));
    assert!(!any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::Call { .. }
    )));
}

#[test]
fn lowers_unary_increment_and_decrement_as_builtins() {
    let mut fx = Fixture::new();

    for name in ["1+", "1-"] {
        let function = fx.cl(name);
        let form = fx.list(&[function, Word::fixnum(4)]);
        let expr = fx.expand(form).expect("expand unary arithmetic");
        let lowered = lower_toplevel(&expr).expect("lower unary arithmetic");

        assert_verifies(&lowered.entry);
        assert!(
            any_op(&lowered.entry, |kind| matches!(
                kind,
                OpKind::Builtin {
                    name: builtin,
                    args,
                    ..
                }
                    if builtin == name && args.len() == 1
            )),
            "{name} should lower to a one-argument builtin"
        );
    }
}

#[test]
fn lowers_local_unary_arithmetic_names_as_functions() {
    let mut fx = Fixture::new();

    for name in ["1+", "1-"] {
        let function = fx.cl(name);
        let argument = fx.user("X");
        let lambda_list = fx.list(&[argument]);
        let definition = fx.list(&[function, lambda_list, argument]);
        let definitions = fx.list(&[definition]);
        let call = fx.list(&[function, Word::fixnum(4)]);
        let form = fx.form("FLET", &[definitions, call]);
        let expr = fx.expand(form).expect("expand local unary function");
        let lowered = lower_toplevel(&expr).expect("lower local unary function");

        assert_verifies(&lowered.entry);
        assert!(!any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::Builtin { name: builtin, .. } if builtin == name
        )));
        assert!(any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::CallClosure { .. }
        )));
    }
}

#[test]
fn lowers_non_common_lisp_unary_arithmetic_names_as_functions() {
    let mut fx = Fixture::new();

    for name in ["1+", "1-"] {
        let function = fx.intern("NCL-TEST", name);
        let form = fx.list(&[function, Word::fixnum(4)]);
        let expr = fx
            .expand(form)
            .expect("expand package-local unary function");
        let lowered = lower_toplevel(&expr).expect("lower package-local unary function");

        assert_verifies(&lowered.entry);
        assert!(!any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::Builtin { name: builtin, .. } if builtin == name
        )));
        assert!(any_op(&lowered.entry, |kind| matches!(
            kind,
            OpKind::CallClosure { .. }
        )));
    }
}

#[test]
fn lexical_type_and_the_forms_emit_word_type_hints() {
    let mut fx = Fixture::new();
    let x = fx.user("X");
    let y = fx.user("Y");
    let binding = fx.list(&[x, y]);
    let bindings = fx.list(&[binding]);
    let type_declaration = fx.cl("TYPE");
    let type_specifier = fx.cl("FIXNUM");
    let declaration = fx.list(&[type_declaration, type_specifier, x]);
    let declare = fx.form("DECLARE", &[declaration]);
    let sum = fx.form("+", &[x, x]);
    let form = fx.form("LET", &[bindings, declare, sum]);
    let lowered = lower_toplevel(&fx.expand(form).expect("expand")).expect("lower");

    assert_verifies(&lowered.entry);
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::TypeHint {
            ty: ncl_ir::ScalarTypeHint::Fixnum,
            ..
        }
    )));

    let integer = fx.cl("INTEGER");
    let the = fx.form("THE", &[integer, y]);
    let lowered = lower_toplevel(&fx.expand(the).expect("expand THE")).expect("lower THE");
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::TypeHint {
            ty: ncl_ir::ScalarTypeHint::Integer,
            ..
        }
    )));
}

#[test]
fn inner_let_binding_shadows_outer_type_declaration() {
    let mut fx = Fixture::new();
    let x = fx.user("X");
    let y = fx.user("Y");
    let z = fx.user("Z");
    let outer_binding = fx.list(&[x, y]);
    let outer_bindings = fx.list(&[outer_binding]);
    let type_declaration = fx.cl("TYPE");
    let fixnum = fx.cl("FIXNUM");
    let declaration = fx.list(&[type_declaration, fixnum, x]);
    let declare = fx.form("DECLARE", &[declaration]);
    let inner_binding = fx.list(&[x, z]);
    let inner_bindings = fx.list(&[inner_binding]);
    let sum = fx.form("+", &[x, x]);
    let inner = fx.form("LET", &[inner_bindings, sum]);
    let outer = fx.form("LET", &[outer_bindings, declare, inner]);
    let lowered = lower_toplevel(&fx.expand(outer).expect("expand")).expect("lower");

    assert_verifies(&lowered.entry);
    assert!(!any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::TypeHint { .. }
    )));
}

#[test]
fn let_star_binding_shadows_outer_type_during_later_initializers() {
    let mut fx = Fixture::new();
    let x = fx.user("X");
    let z = fx.user("Z");
    let outer_binding = fx.list(&[x, Word::fixnum(1)]);
    let outer_bindings = fx.list(&[outer_binding]);
    let type_symbol = fx.cl("TYPE");
    let fixnum = fx.cl("FIXNUM");
    let declaration = fx.list(&[type_symbol, fixnum, x]);
    let declare = fx.form("DECLARE", &[declaration]);
    let first = fx.list(&[x, Word::fixnum(2)]);
    let second = fx.list(&[z, x]);
    let bindings = fx.list(&[first, second]);
    let inner = fx.form("LET*", &[bindings, z]);
    let outer = fx.form("LET", &[outer_bindings, declare, inner]);
    let lowered = lower_toplevel(&fx.expand(outer).expect("expand")).expect("lower");

    assert_verifies(&lowered.entry);
    assert!(!any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::TypeHint { .. }
    )));
}

#[test]
fn lambda_parameters_shadow_outer_type_declarations() {
    let mut fx = Fixture::new();
    let x = fx.user("X");
    let outer_binding = fx.list(&[x, Word::fixnum(1)]);
    let outer_bindings = fx.list(&[outer_binding]);
    let type_symbol = fx.cl("TYPE");
    let fixnum = fx.cl("FIXNUM");
    let declaration = fx.list(&[type_symbol, fixnum, x]);
    let declare = fx.form("DECLARE", &[declaration]);
    let lambda_symbol = fx.cl("LAMBDA");
    let lambda_list = fx.list(&[x]);
    let lambda = fx.list(&[lambda_symbol, lambda_list, x]);
    let call = fx.list(&[lambda, Word::fixnum(2)]);
    let outer = fx.form("LET", &[outer_bindings, declare, call]);
    let lowered = lower_toplevel(&fx.expand(outer).expect("expand")).expect("lower");

    assert_eq!(lowered.nested.len(), 1);
    assert_verifies(&lowered.nested[0]);
    assert!(!any_op(&lowered.nested[0], |kind| matches!(
        kind,
        OpKind::TypeHint { .. }
    )));
}

#[test]
fn local_function_parameters_shadow_outer_type_declarations() {
    let mut fx = Fixture::new();
    let x = fx.user("X");
    let f = fx.user("F");
    let outer_binding = fx.list(&[x, Word::fixnum(1)]);
    let outer_bindings = fx.list(&[outer_binding]);
    let type_symbol = fx.cl("TYPE");
    let fixnum = fx.cl("FIXNUM");
    let declaration = fx.list(&[type_symbol, fixnum, x]);
    let declare = fx.form("DECLARE", &[declaration]);
    let function_lambda_list = fx.list(&[x]);
    let definition = fx.list(&[f, function_lambda_list, x]);
    let definitions = fx.list(&[definition]);
    let call = fx.list(&[f, Word::fixnum(2)]);
    let flet = fx.form("FLET", &[definitions, call]);
    let outer = fx.form("LET", &[outer_bindings, declare, flet]);
    let lowered = lower_toplevel(&fx.expand(outer).expect("expand")).expect("lower");

    assert_eq!(lowered.nested.len(), 1);
    assert_verifies(&lowered.nested[0]);
    assert!(!any_op(&lowered.nested[0], |kind| matches!(
        kind,
        OpKind::TypeHint { .. }
    )));
}

#[test]
fn ftype_hints_direct_named_call_results_and_speed_zero_is_scoped() {
    let mut fx = Fixture::new();
    let function_type_name = fx.cl("FUNCTION");
    let fixnum = fx.cl("FIXNUM");
    let function_type = fx.list(&[function_type_name, Word::NIL, fixnum]);
    let ftype_name = fx.cl("FTYPE");
    let function_name = fx.user("F");
    let ftype = fx.list(&[ftype_name, function_type, function_name]);
    let declare_ftype = fx.form("DECLARE", &[ftype]);
    let call = fx.list(&[function_name]);
    let locally = fx.form("LOCALLY", &[declare_ftype, call]);
    let lowered = lower_toplevel(&fx.expand(locally).expect("expand FTYPE")).expect("lower FTYPE");
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::TypeHint {
            ty: ncl_ir::ScalarTypeHint::Fixnum,
            ..
        }
    )));

    let optimize = fx.cl("OPTIMIZE");
    let speed = fx.cl("SPEED");
    let speed_zero_quality = fx.list(&[speed, Word::fixnum(0)]);
    let speed_zero = fx.list(&[optimize, speed_zero_quality]);
    let declare_slow = fx.form("DECLARE", &[speed_zero]);
    let slow_call = fx.form("+", &[Word::fixnum(1), Word::fixnum(2)]);
    let speed_three_quality = fx.list(&[speed, Word::fixnum(3)]);
    let speed_three = fx.list(&[optimize, speed_three_quality]);
    let declare_fast = fx.form("DECLARE", &[speed_three]);
    let fast_call = fx.form("+", &[Word::fixnum(3), Word::fixnum(4)]);
    let nested = fx.form("LOCALLY", &[declare_fast, fast_call]);
    let form = fx.form("LOCALLY", &[declare_slow, slow_call, nested]);
    let lowered =
        lower_toplevel(&fx.expand(form).expect("expand optimize")).expect("lower optimize");
    let disabled = lowered.entry.blocks[0]
        .ops
        .iter()
        .filter_map(|op| match &op.kind {
            OpKind::Builtin {
                specialization_disabled,
                ..
            } => Some(*specialization_disabled),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(disabled, vec![true, false]);
}

#[test]
fn lowers_catch_throw_with_a_handler_region() {
    let mut fx = Fixture::new();
    let catch = fx.cl("CATCH");
    let throw = fx.cl("THROW");
    let tag = fx.keyword("TAG");
    let throw_form = fx.list(&[throw, tag, Word::fixnum(7)]);
    let form = fx.list(&[catch, tag, throw_form]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");

    assert_verifies(&lowered.entry);
    assert_eq!(lowered.entry.handler_regions.len(), 1);
    assert_eq!(lowered.entry.handler_regions[0].kind, HandlerKind::Catch);
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::EnterHandler { .. }
    )));
    assert!(any_op(&lowered.entry, |kind| matches!(
        kind,
        OpKind::LeaveHandler { .. }
    )));
    assert!(any_op(
        &lowered.entry,
        |kind| matches!(kind, OpKind::Builtin { name, .. } if name == "throw")
    ));
    assert!(any_terminator(&lowered.entry, |term| matches!(
        term,
        Terminator::Throw { .. }
    )));
}

#[test]
fn lowers_unwind_protect_and_progv_with_handler_regions() {
    let mut fx = Fixture::new();
    let unwind = fx.cl("UNWIND-PROTECT");
    let cleanup = fx.form("CLEANUP", &[]);
    let unwind_form = fx.list(&[unwind, Word::NIL, cleanup]);
    let expr = fx.expand(unwind_form).expect("expand unwind-protect");
    let lowered = lower_toplevel(&expr).expect("lower unwind-protect");
    assert_verifies(&lowered.entry);
    assert!(
        lowered
            .entry
            .handler_regions
            .iter()
            .any(|region| region.kind == HandlerKind::UnwindProtect)
    );

    let progv = fx.cl("PROGV");
    let symbol = fx.user("X");
    let symbols = symbol;
    let values = Word::fixnum(1);
    let progv_form = fx.list(&[progv, symbols, values, symbol]);
    let expr = fx.expand(progv_form).expect("expand progv");
    let lowered = lower_toplevel(&expr).expect("lower progv");
    assert_verifies(&lowered.entry);
    assert!(
        lowered
            .entry
            .handler_regions
            .iter()
            .any(|region| region.kind == HandlerKind::Progv)
    );
}

#[test]
fn lowers_macrolet_and_symbol_macrolet_bodies() {
    let mut fx = Fixture::new();
    let symbol_macrolet = fx.cl("SYMBOL-MACROLET");
    let name = fx.user("X");
    let definition = fx.list(&[name, Word::fixnum(9)]);
    let definitions = fx.list(&[definition]);
    let form = fx.list(&[symbol_macrolet, definitions, name]);
    let expr = fx.expand(form).expect("expand symbol-macrolet");
    let lowered = lower_toplevel(&expr).expect("lower symbol-macrolet");
    assert_verifies(&lowered.entry);
}

#[test]
fn lowers_return_from_inside_a_lambda_with_a_catch_region() {
    let mut fx = Fixture::new();
    let block = fx.cl("BLOCK");
    let return_from = fx.cl("RETURN-FROM");
    let lambda = fx.cl("LAMBDA");
    let name = fx.user("B");
    let lambda_body = fx.list(&[return_from, name, Word::fixnum(11)]);
    let lambda_form = fx.list(&[lambda, Word::NIL, lambda_body]);
    let call = fx.list(&[lambda_form]);
    let form = fx.list(&[block, name, call]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel(&expr).expect("lower");
    assert_verifies(&lowered.entry);
    assert_eq!(lowered.nested.len(), 1);
    assert!(
        lowered
            .entry
            .handler_regions
            .iter()
            .any(|region| region.kind == HandlerKind::Catch)
    );
    assert!(any_terminator(&lowered.nested[0], |term| matches!(
        term,
        Terminator::Throw { .. }
    )));
    assert_verifies(&lowered.nested[0]);
}

#[test]
fn lowers_multiple_value_call_return_with_value_restoration() {
    let mut fx = Fixture::new();
    let block = fx.cl("BLOCK");
    let multiple_value_call = fx.cl("MULTIPLE-VALUE-CALL");
    let function = fx.cl("FUNCTION");
    let lambda = fx.cl("LAMBDA");
    let values = fx.cl("VALUES");
    let return_from = fx.cl("RETURN-FROM");
    let value = fx.user("VALUE");
    let status = fx.user("STATUS");
    let lambda_list = fx.list(&[value, status]);
    let returned_values = fx.list(&[values, value, status]);
    let return_form = fx.list(&[return_from, Word::NIL, returned_values]);
    let lambda_form = fx.list(&[lambda, lambda_list, return_form]);
    let function_designator = fx.list(&[function, lambda_form]);
    let initial_values = fx.list(&[values, Word::fixnum(1), Word::fixnum(2)]);
    let multiple_value_call_form =
        fx.list(&[multiple_value_call, function_designator, initial_values]);
    let block_form = fx.list(&[block, Word::NIL, multiple_value_call_form]);
    let list = fx.cl("LIST");
    let list_designator = fx.list(&[function, list]);
    let form = fx.list(&[multiple_value_call, list_designator, block_form]);

    let expr = fx.expand(form).expect("expand multiple-value-call return");
    let lowered = lower_toplevel_for_eval(&expr, 0).expect("lower multiple-value-call return");
    assert_verifies(&lowered.entry);
    for nested in &lowered.nested {
        assert_verifies(nested);
    }

    let handler_region = lowered
        .entry
        .handler_regions
        .iter()
        .find(|region| region.kind == HandlerKind::Catch)
        .expect("escaping block catch region");
    let handler = lowered
        .entry
        .blocks
        .iter()
        .find(|block| block.id == handler_region.handler)
        .expect("escaping block handler");
    assert!(
        handler.ops.iter().any(|op| matches!(
            &op.kind,
            OpKind::CallClosure { args, .. } if args.len() == 2
        )),
        "the catch handler restores the multiple-value list"
    );
}

#[test]
fn escaping_block_return_preserves_multiple_values_and_live_cells() {
    let mut fx = Fixture::new();
    let block = fx.cl("BLOCK");
    let let_name = fx.cl("LET");
    let multiple_value_call = fx.cl("MULTIPLE-VALUE-CALL");
    let function = fx.cl("FUNCTION");
    let lambda = fx.cl("LAMBDA");
    let progn = fx.cl("PROGN");
    let setq = fx.cl("SETQ");
    let if_name = fx.cl("IF");
    let values = fx.cl("VALUES");
    let return_from = fx.cl("RETURN-FROM");
    let list = fx.cl("LIST");
    let cell = fx.user("CELL");
    let local = fx.user("LOCAL");
    let first = fx.user("FIRST");
    let second = fx.user("SECOND");

    let lambda_list = fx.list(&[first, second]);
    let assign_parameter = fx.list(&[setq, first, first]);
    let assign_cell = fx.list(&[setq, cell, first]);
    let returned_values = fx.list(&[values, first, second]);
    let return_form = fx.list(&[return_from, Word::NIL, returned_values]);
    let lambda_body = fx.list(&[progn, assign_parameter, assign_cell, return_form]);
    let lambda_form = fx.list(&[lambda, lambda_list, lambda_body]);
    let function_designator = fx.list(&[function, lambda_form]);
    let initial_values = fx.list(&[values, Word::fixnum(11), Word::fixnum(22)]);
    let multiple_value_call_form =
        fx.list(&[multiple_value_call, function_designator, initial_values]);
    let assign_local = fx.list(&[setq, local, Word::fixnum(1)]);
    let assign_cell_else = fx.list(&[setq, cell, Word::fixnum(2)]);
    let if_form = fx.list(&[
        if_name,
        Word::fixnum(1),
        multiple_value_call_form,
        assign_cell_else,
    ]);
    let block_form = fx.list(&[block, Word::NIL, assign_local, if_form]);

    let cell_binding = fx.list(&[cell, Word::fixnum(0)]);
    let local_binding = fx.list(&[local, Word::fixnum(0)]);
    let bindings = fx.list(&[cell_binding, local_binding]);
    let body = fx.list(&[let_name, bindings, block_form]);
    let list_designator = fx.list(&[function, list]);
    let form = fx.list(&[multiple_value_call, list_designator, body]);

    let expr = fx
        .expand(form)
        .expect("expand escaping block multiple values");
    let lowered = lower_toplevel_for_eval(&expr, 0).expect("lower escaping block multiple values");
    assert_verifies(&lowered.entry);
    for nested in &lowered.nested {
        assert_verifies(nested);
    }

    let handler_region = lowered
        .entry
        .handler_regions
        .iter()
        .find(|region| region.kind == HandlerKind::Catch)
        .expect("escaping block catch region");
    assert_eq!(
        handler_region.binding_targets.len(),
        2,
        "assigned bindings are live across the escaping closure"
    );
    let handler = lowered
        .entry
        .blocks
        .iter()
        .find(|block| block.id == handler_region.handler)
        .expect("escaping block handler");
    assert_eq!(
        handler.params.len(),
        3,
        "handler receives value and live bindings"
    );
    assert!(
        handler.ops.iter().any(|op| matches!(
            &op.kind,
            OpKind::CallClosure { args, .. } if args.len() == 2
        )),
        "the catch handler restores the multiple-value list"
    );
    let Terminator::Jump { target, args } = &handler.terminator else {
        panic!("escaping block handler jumps to its exit");
    };
    assert_eq!(args.len(), 3, "handler forwards value and live bindings");
    let exit = lowered
        .entry
        .blocks
        .iter()
        .find(|block| block.id == *target)
        .expect("escaping block exit");
    assert_eq!(exit.params.len(), 3, "exit merges value and live bindings");
}

#[test]
fn escaping_block_restores_an_uncaptured_assigned_variable_through_the_handler() {
    let mut fx = Fixture::new();
    let block = fx.cl("BLOCK");
    let let_name = fx.cl("LET");
    let setq = fx.cl("SETQ");
    let unwind_protect = fx.cl("UNWIND-PROTECT");
    let return_from = fx.cl("RETURN-FROM");
    let value = fx.user("VALUE");

    let binding = fx.list(&[value, Word::fixnum(0)]);
    let bindings = fx.list(&[binding]);
    let assign_value = fx.list(&[setq, value, Word::fixnum(1)]);
    let return_form = fx.list(&[return_from, Word::NIL, value]);
    let unwind_form = fx.list(&[unwind_protect, return_form, Word::NIL]);
    let block_form = fx.list(&[block, Word::NIL, assign_value, unwind_form]);
    let form = fx.list(&[let_name, bindings, block_form]);

    let expr = fx
        .expand(form)
        .expect("expand escaping block with unwind-protect");
    let lowered = lower_toplevel(&expr).expect("lower escaping block with unwind-protect");
    assert_verifies(&lowered.entry);
    for nested in &lowered.nested {
        assert_verifies(nested);
    }

    let handler_region = lowered
        .entry
        .handler_regions
        .iter()
        .find(|region| region.kind == HandlerKind::Catch)
        .expect("escaping block catch region");
    assert_eq!(
        handler_region.binding_targets.len(),
        1,
        "a variable assigned inside the region is a cell the handler restores"
    );
    let handler = lowered
        .entry
        .blocks
        .iter()
        .find(|block| block.id == handler_region.handler)
        .expect("escaping block handler");
    assert_eq!(
        handler.params.len(),
        2,
        "handler receives the return value and the cell"
    );
}

/// An operator lowered inline writes no value count, and `setq` returns one
/// value, so neither may keep the count its operand call published.
#[test]
fn eval_lowering_resets_the_value_count_after_an_operand_call() {
    let mut fx = Fixture::new();
    let floor = fx.cl("FLOOR");
    let call = fx.list(&[floor, Word::fixnum(7)]);
    let addition = fx.form("+", &[Word::fixnum(1), call]);
    let name = fx.user("X");
    let assignment = fx.form("SETQ", &[name, call]);

    let tagbody = fx.form("TAGBODY", &[call]);
    let pair = fx.list(&[name, call]);
    let bindings = fx.list(&[pair]);
    let empty_let = fx.form("LET", &[bindings]);
    let load_time = fx.form("LOAD-TIME-VALUE", &[call]);

    for form in [addition, assignment, tagbody, empty_let, load_time] {
        let expr = fx.expand(form).expect("expand");
        let lowered = lower_toplevel_for_eval(&expr, 0).expect("EVAL lower");
        assert_verifies(&lowered.entry);
        let operations = lowered
            .entry
            .blocks
            .iter()
            .flat_map(|block| &block.ops)
            .map(|op| &op.kind)
            .collect::<Vec<_>>();
        let after_call = operations
            .iter()
            .rposition(|kind| matches!(kind, OpKind::CallClosure { .. }))
            .expect("operand call");
        assert!(operations.iter().skip(after_call).any(|kind| {
            matches!(kind, OpKind::SetMultipleValues { values } if values.len() == 1)
        }));
    }
}

#[test]
fn a_block_without_an_exit_accepts_a_variable_moved_into_a_cell() {
    let mut fx = Fixture::new();
    let name = fx.user("X");
    let assignment = fx.form("SETQ", &[name, Word::fixnum(2)]);
    let protected = fx.form("UNWIND-PROTECT", &[assignment, name]);
    let parameters = fx.list(&[name]);
    let function = fx.user("F");
    let definition = fx.list(&[function, parameters, protected, name]);
    let definitions = fx.list(&[definition]);
    let call = fx.list(&[function, Word::fixnum(1)]);
    let form = fx.form("FLET", &[definitions, call]);

    let expr = fx.expand(form).expect("expand");
    let lowered = lower_toplevel_for_eval(&expr, 0).expect("EVAL lower");
    assert_verifies(&lowered.entry);
    for function in &lowered.nested {
        assert_verifies(function);
    }
}

#[test]
fn an_escaping_block_hands_its_handler_values_defined_outside_the_region() {
    let mut fx = Fixture::new();
    let name = fx.user("N");
    let top = fx.user("TOP");
    let zero = fx.list(&[name, Word::fixnum(0)]);
    let bindings = fx.list(&[zero]);
    let exit = fx.form("RETURN-FROM", &[Word::NIL]);
    let lambda = fx.form("LAMBDA", &[Word::NIL, exit]);
    let call = fx.form("FUNCALL", &[lambda]);
    let step = fx.form("SETQ", &[name, Word::fixnum(1)]);
    let again = fx.form("GO", &[top]);
    let looped = fx.form("TAGBODY", &[top, step, call, again]);
    let block = fx.form("BLOCK", &[Word::NIL, looped]);
    let form = fx.form("LET", &[bindings, block, name]);

    let expr = fx.expand(form).expect("expand");
    let function = lower_toplevel_for_eval(&expr, 0).expect("EVAL lower").entry;
    assert_verifies(&function);
    assert!(!function.handler_regions.is_empty());
    for region in &function.handler_regions {
        for target in &region.binding_targets {
            let defined_inside = function
                .blocks
                .iter()
                .filter(|block| region.protected.contains(&block.id))
                .any(|block| {
                    block.params.iter().any(|param| param.value == *target)
                        || block
                            .ops
                            .iter()
                            .any(|op| op.results.iter().any(|(value, _)| value == target))
                });
            assert!(
                !defined_inside,
                "{target:?} is defined inside the region\n{function}"
            );
        }
    }
}

#[test]
fn a_catch_handler_restores_the_thrown_values() {
    let mut fx = Fixture::new();
    let quote = fx.cl("QUOTE");
    let symbol = fx.user("A");
    let tag = fx.list(&[quote, symbol]);
    let throw = fx.form("THROW", &[tag, Word::fixnum(0)]);
    let form = fx.form("CATCH", &[tag, throw]);

    let expr = fx.expand(form).expect("expand");
    let function = lower_toplevel_for_eval(&expr, 0).expect("EVAL lower").entry;
    assert_verifies(&function);
    assert!(!function.handler_regions.is_empty());
    for region in &function.handler_regions {
        assert!(function.blocks.iter().any(|block| {
            block.id == region.handler
                && block.params.first().is_some_and(|received| {
                    block.ops.iter().any(|op| {
                        matches!(&op.kind, OpKind::CallClosure { args, .. } if args.get(1) == Some(&received.value))
                    })
                })
        }));
    }
}

#[test]
fn a_global_function_reference_checks_for_an_empty_cell() {
    let mut fx = Fixture::new();
    let name = fx.user("NO-SUCH-FUNCTION");
    let form = fx.form("FUNCTION", &[name]);

    let expr = fx.expand(form).expect("expand");
    let function = lower_toplevel_for_eval(&expr, 0).expect("EVAL lower").entry;
    assert_verifies(&function);
    assert!(any_op(&function, |op| matches!(
        op,
        OpKind::CallClosure { .. }
    )));
}

/// A lowering error in any subform reaches the caller instead of producing IR.
#[test]
fn a_lowering_error_in_any_subform_is_reported() {
    let mut fx = Fixture::new();
    let quote = fx.cl("QUOTE");
    let symbol = fx.user("K");
    let tag = fx.list(&[quote, symbol]);
    let missing = fx.user("NOWHERE");
    let exit = fx.form("GO", &[missing]);
    let one = Word::fixnum(1);
    let name = fx.user("X");
    let function = fx.user("F");
    let definition = fx.list(&[function, Word::NIL, exit]);
    let definitions = fx.list(&[definition]);
    let binding = fx.list(&[name, exit]);
    let bindings = fx.list(&[binding]);
    let block = fx.user("B");
    let leave = fx.form("RETURN-FROM", &[block]);
    let thunk = fx.form("LAMBDA", &[Word::NIL, leave]);
    let escape = fx.form("FUNCALL", &[thunk]);
    let leave_with_exit = fx.form("RETURN-FROM", &[block, exit]);
    let leave_one = fx.form("RETURN-FROM", &[block, one]);
    let leave_through_cleanup = fx.form("UNWIND-PROTECT", &[leave_one, exit]);
    let nonlocal_thunk = fx.form("LAMBDA", &[Word::NIL, leave_with_exit]);
    let nonlocal_leave = fx.form("FUNCALL", &[nonlocal_thunk]);
    let top = fx.user("TOP");
    let again = fx.form("GO", &[top]);
    let again_thunk = fx.form("LAMBDA", &[Word::NIL, again]);
    let nonlocal_go = fx.form("FUNCALL", &[again_thunk]);

    let forms = [
        fx.form("IF", &[exit, one]),
        fx.form("IF", &[one, exit]),
        fx.form("IF", &[one, one, exit]),
        fx.form("CATCH", &[exit, one]),
        fx.form("CATCH", &[tag, exit]),
        fx.form("THROW", &[exit, one]),
        fx.form("THROW", &[tag, exit]),
        fx.form("MULTIPLE-VALUE-PROG1", &[exit]),
        fx.form("MULTIPLE-VALUE-PROG1", &[one, exit]),
        fx.form("BLOCK", &[block, escape, exit]),
        fx.form("SETQ", &[name, exit]),
        fx.form("LOAD-TIME-VALUE", &[exit]),
        fx.form("LET", &[bindings]),
        fx.form("LET", &[Word::NIL, exit]),
        fx.form("FLET", &[definitions]),
        fx.form("LABELS", &[definitions]),
        fx.form("FLET", &[Word::NIL, exit]),
        fx.form("LABELS", &[Word::NIL, exit]),
        fx.form("LOCALLY", &[exit]),
        fx.form("BLOCK", &[block, exit]),
        fx.form("BLOCK", &[block, leave_with_exit]),
        fx.form("BLOCK", &[block, leave_through_cleanup]),
        fx.form("BLOCK", &[block, nonlocal_leave]),
        fx.form("TAGBODY", &[exit]),
        fx.form("TAGBODY", &[top, nonlocal_go, exit]),
    ];
    for (index, form) in forms.into_iter().enumerate() {
        let expr = fx.expand(form).expect("expand");
        assert!(
            matches!(
                lower_toplevel_for_eval(&expr, 0),
                Err(LowerError::EscapingControl { .. })
            ),
            "form {index} did not report its unresolved exit"
        );
    }
}

#[test]
fn a_toplevel_throw_lowers_without_a_block_after_the_exit() {
    let mut fx = Fixture::new();
    let quote = fx.cl("QUOTE");
    let symbol = fx.user("K");
    let tag = fx.list(&[quote, symbol]);
    let form = fx.form("THROW", &[tag, Word::fixnum(1)]);

    let expr = fx.expand(form).expect("expand");
    for lowered in [lower_toplevel(&expr), lower_toplevel_for_eval(&expr, 0)] {
        assert_verifies(&lowered.expect("lower").entry);
    }
}

/// Forms after a `BLOCK` that never returns still lower to verifiable IR.
#[test]
fn a_block_that_never_returns_can_be_an_operand() {
    let mut fx = Fixture::new();
    let quote = fx.cl("QUOTE");
    let symbol = fx.user("K");
    let tag = fx.list(&[quote, symbol]);
    let one = Word::fixnum(1);
    let two = Word::fixnum(2);

    let throw = fx.form("THROW", &[tag, one]);
    let thrown = fx.form("BLOCK", &[Word::NIL, throw]);
    let branch = fx.form("IF", &[thrown, two, Word::fixnum(3)]);
    let caught = fx.form("CATCH", &[tag, branch]);

    let outer = fx.user("OUT");
    let variable = fx.user("S");
    let top = fx.user("TOP");
    let assign = fx.form("SETQ", &[variable, one]);
    let leave = fx.form("RETURN-FROM", &[outer, variable]);
    let test = fx.form("IF", &[variable, leave]);
    let again = fx.form("GO", &[top]);
    let tagbody = fx.form("TAGBODY", &[top, assign, test, again]);
    let looping = fx.form("BLOCK", &[Word::NIL, tagbody]);
    let chosen = fx.form("IF", &[looping, one, two]);
    let after = fx.form("BLOCK", &[outer, chosen]);
    let binding = fx.list(&[variable, Word::fixnum(0)]);
    let bindings = fx.list(&[binding]);
    let looped = fx.form("LET", &[bindings, after]);

    for (index, form) in [caught, looped].into_iter().enumerate() {
        let expr = fx.expand(form).expect("expand");
        let lowered = lower_toplevel_for_eval(&expr, 0).expect("lower");
        if let Err(errors) = verify(&lowered.entry) {
            panic!(
                "form {index} does not verify: {errors:?}\n{}",
                lowered.entry
            );
        }
    }
}

/// Rule: a form that leaves early skips what would have consumed its value.
#[test]
fn an_exit_in_a_throw_tag_or_prog1_first_form_lowers_nothing_after_it() {
    let name = SymbolRef::interned("COMMON-LISP-USER", "B");
    let leave = Expr::ReturnFrom {
        name: name.clone(),
        value: None,
    };
    for body in [
        Expr::Throw {
            tag: Box::new(leave.clone()),
            value: Box::new(Expr::Constant(Literal::Nil)),
        },
        Expr::MultipleValueProg1 {
            first: Box::new(leave),
            forms: vec![Expr::Constant(Literal::Nil)],
        },
    ] {
        let block = Expr::Block {
            name: name.clone(),
            body: vec![body],
        };
        let lowered = lower_toplevel(&block).expect("lower");
        assert_verifies(&lowered.entry);
        assert!(!any_op(&lowered.entry, |op| matches!(
            op,
            OpKind::Builtin { name, .. } if name == "throw"
        )));
    }
}
