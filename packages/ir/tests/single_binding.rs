//! Single-binding handler validation and text round trips.

use ncl_ir::{
    BasicBlock, BlockId, Constant, ConstantIndex, DebugLocation, DebugLocationId, FileId, FormId,
    Function, FunctionId, HandlerKind, HandlerRegion, HandlerRegionId, Op, OpKind, Terminator, Ty,
    ValueId, VerifyError, parse, verify,
};

fn binding_function() -> Function {
    let region = HandlerRegionId(0);
    let constant = |value| Op {
        results: vec![(ValueId(value), Ty::Word)],
        kind: OpKind::Const {
            result: ConstantIndex(0),
        },
        loc: None,
    };
    Function {
        id: FunctionId(1),
        name: "single-binding".into(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                params: Vec::new(),
                ops: vec![
                    constant(1),
                    constant(2),
                    Op {
                        results: Vec::new(),
                        kind: OpKind::EnterHandler { region },
                        loc: None,
                    },
                    Op {
                        results: Vec::new(),
                        kind: OpKind::LeaveHandler { region },
                        loc: None,
                    },
                ],
                terminator: Terminator::Return { values: Vec::new() },
            },
            BasicBlock {
                id: BlockId(1),
                params: Vec::new(),
                ops: Vec::new(),
                terminator: Terminator::Return { values: Vec::new() },
            },
        ],
        locals: Vec::new(),
        constants: vec![Constant::Nil],
        handler_regions: vec![HandlerRegion {
            id: region,
            kind: HandlerKind::SingleBinding,
            protected: vec![BlockId(0)],
            handler: BlockId(1),
            cleanup: None,
            catch_tag: None,
            binding_targets: vec![ValueId(1), ValueId(2)],
            depth: 0,
            parent: None,
        }],
        debug: Vec::new(),
    }
}

#[test]
fn single_binding_round_trips_and_verifies() {
    let function = binding_function();
    assert_eq!(parse(&function.to_string()), Ok(function.clone()));
    assert_eq!(verify(&function), Ok(()));
}

#[test]
fn single_binding_round_trips_with_source_locations() {
    let mut function = binding_function();
    function.debug.push(DebugLocation {
        file: FileId(2),
        line: 7,
        column: 4,
        form: FormId(3),
    });
    function.blocks[0].ops[2].loc = Some(DebugLocationId(0));
    assert_eq!(parse(&function.to_string()), Ok(function.clone()));
    assert_eq!(verify(&function), Ok(()));
}

#[test]
fn parser_rejects_a_source_location_outside_the_id_range() {
    let mut function = binding_function();
    function.blocks[0].ops[2].loc = Some(DebugLocationId(0xabcd_ef12));
    let source = function.to_string();
    assert_eq!(source.matches(",abcdef12,").count(), 1);
    let invalid = source.replace(",abcdef12,", ",100000000,");
    assert!(parse(&invalid).is_err());
}

#[test]
fn single_binding_rejects_wrong_operands_and_handler_metadata() {
    let original = binding_function();
    for targets in [
        vec![],
        vec![ValueId(1)],
        vec![ValueId(1), ValueId(2), ValueId(1)],
    ] {
        let mut function = original.clone();
        function.handler_regions[0].binding_targets = targets;
        assert!(
            verify(&function)
                .is_err_and(|errors| errors.contains(&VerifyError::HandlerMismatch(BlockId(1))))
        );
    }
    for tag in [true, false] {
        let mut function = original.clone();
        if tag {
            function.handler_regions[0].catch_tag = Some(ValueId(1));
        } else {
            function.handler_regions[0].cleanup = Some(BlockId(1));
        }
        assert!(
            verify(&function)
                .is_err_and(|errors| errors.contains(&VerifyError::HandlerMismatch(BlockId(1))))
        );
    }
}
