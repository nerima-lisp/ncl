use super::known_address_provenance;
use crate::{
    BasicBlock, BlockId, BlockParam, Convert, Function, FunctionId, HandlerKind, HandlerRegion,
    HandlerRegionId, Op, OpKind, Param, Terminator, Ty, ValueId,
};
use std::collections::{HashMap, HashSet};

const WORDS_PER_BLOCK: u32 = 2;

fn function(params: &[Ty], blocks: Vec<BasicBlock>) -> Function {
    Function {
        id: FunctionId(0),
        name: "copies".into(),
        params: params
            .iter()
            .map(|ty| Param {
                name: "p".into(),
                ty: *ty,
            })
            .collect(),
        return_types: Vec::new(),
        blocks,
        locals: Vec::new(),
        constants: Vec::new(),
        handler_regions: Vec::new(),
        debug: Vec::new(),
    }
}

fn op(value: u32, kind: OpKind) -> Op {
    Op {
        results: vec![(ValueId(value), Ty::Word)],
        kind,
        loc: None,
    }
}

fn jump(target: u32, args: &[u32]) -> Terminator {
    Terminator::Jump {
        target: BlockId(target),
        args: args.iter().copied().map(ValueId).collect(),
    }
}

fn known(function: &Function) -> HashSet<ValueId> {
    let blocks = function
        .blocks
        .iter()
        .map(|block| (block.id, block))
        .collect::<HashMap<_, _>>();
    known_address_provenance(function, &blocks)
}

/// Every source of each value: `None` marks a typed address, an empty list an unproven value.
type Sources = HashMap<ValueId, Option<Vec<ValueId>>>;

/// Adds a value once all of its sources are present, in whole rounds, until a round adds nothing.
fn reached_by_rounds(sources: &Sources) -> HashSet<ValueId> {
    let mut reached = HashSet::new();
    loop {
        let round = sources
            .iter()
            .filter(|(value, sources)| {
                !reached.contains(*value)
                    && sources.as_ref().is_none_or(|sources| {
                        !sources.is_empty() && sources.iter().all(|source| reached.contains(source))
                    })
            })
            .map(|(value, _)| *value)
            .collect::<Vec<_>>();
        if round.is_empty() {
            return reached;
        }
        reached.extend(round);
    }
}

#[test]
fn generated_copy_graphs_match_round_based_reachability() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = |bound: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        u32::try_from(state % u64::from(bound)).unwrap_or(0)
    };
    let mut proven_copies = 0;
    for _ in 0..2_000 {
        let count = 1 + random(6);
        let ops = 1 + random(4);
        let first_op = 2 + count * WORDS_PER_BLOCK;
        let values = first_op + count * ops;
        let mut sources = Sources::from([(ValueId(0), None), (ValueId(1), Some(Vec::new()))]);
        let mut blocks = Vec::new();
        let mut edges = HashMap::<u32, Vec<Vec<ValueId>>>::new();
        for id in 0..count {
            let block_ops = (0..ops)
                .map(|index| {
                    let value = first_op + id * ops + index;
                    let source = ValueId(random(values));
                    let (kind, origin) = match random(6) {
                        0 => (OpKind::LoadFunctionObject, Some(Vec::new())),
                        1 => (
                            OpKind::Convert {
                                op: Convert::AddressToWord,
                                value: ValueId(0),
                            },
                            Some(vec![ValueId(0)]),
                        ),
                        2..=5 => (OpKind::Move { value: source }, Some(vec![source])),
                        other => unreachable!("random(6) returned {other}"),
                    };
                    sources.insert(ValueId(value), origin);
                    op(value, kind)
                })
                .collect();
            let target = random(count);
            let args = [random(values), random(values)];
            edges
                .entry(target)
                .or_default()
                .push(args.map(ValueId).to_vec());
            blocks.push(BasicBlock {
                id: BlockId(id),
                params: (0..WORDS_PER_BLOCK)
                    .map(|index| BlockParam {
                        value: ValueId(2 + id * WORDS_PER_BLOCK + index),
                        ty: Ty::Word,
                    })
                    .collect(),
                ops: block_ops,
                terminator: jump(target, &args),
            });
        }
        for id in 0..count {
            for index in 0..WORDS_PER_BLOCK {
                let arguments = edges
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .filter_map(|args| args.get(usize::try_from(index).ok()?).copied())
                    .collect();
                sources.insert(ValueId(2 + id * WORDS_PER_BLOCK + index), Some(arguments));
            }
        }
        let expected = reached_by_rounds(&sources);
        proven_copies += expected.len() - 1;
        let function = function(&[Ty::Address, Ty::Word], blocks);
        assert_eq!(known(&function), expected, "{function:?}");
    }
    assert!(proven_copies > 1_000);
}

#[test]
fn copy_cycle_stays_unproven_even_when_an_address_enters_it() {
    for entry_argument in [0, 1, 2] {
        let looped = function(
            &[Ty::Address, Ty::Word],
            vec![
                BasicBlock {
                    id: BlockId(0),
                    params: Vec::new(),
                    ops: Vec::new(),
                    terminator: jump(1, &[entry_argument]),
                },
                BasicBlock {
                    id: BlockId(1),
                    params: vec![BlockParam {
                        value: ValueId(2),
                        ty: Ty::Word,
                    }],
                    ops: vec![op(3, OpKind::Move { value: ValueId(2) })],
                    terminator: jump(1, &[3]),
                },
            ],
        );
        assert_eq!(
            known(&looped),
            HashSet::from([ValueId(0)]),
            "{entry_argument}"
        );
    }
}

#[test]
fn edge_with_the_wrong_argument_count_leaves_parameters_unproven() {
    let mismatched = function(
        &[Ty::Address],
        vec![
            BasicBlock {
                id: BlockId(0),
                params: Vec::new(),
                ops: Vec::new(),
                terminator: jump(1, &[0, 0]),
            },
            BasicBlock {
                id: BlockId(1),
                params: vec![BlockParam {
                    value: ValueId(1),
                    ty: Ty::Word,
                }],
                ops: Vec::new(),
                terminator: Terminator::Return { values: Vec::new() },
            },
        ],
    );
    assert_eq!(known(&mismatched), HashSet::from([ValueId(0)]));
}

#[test]
fn copies_of_a_value_with_an_unproven_definition_stay_unproven() {
    let redefined = function(
        &[Ty::Address],
        vec![BasicBlock {
            id: BlockId(0),
            params: Vec::new(),
            ops: vec![
                op(0, OpKind::LoadFunctionObject),
                op(1, OpKind::Move { value: ValueId(0) }),
                op(2, OpKind::Move { value: ValueId(1) }),
            ],
            terminator: Terminator::Return { values: Vec::new() },
        }],
    );
    assert_eq!(known(&redefined), HashSet::new());
}

#[test]
fn handler_edge_leaves_block_parameters_unproven() {
    let handler_region = |handler, cleanup| HandlerRegion {
        id: HandlerRegionId(0),
        kind: HandlerKind::UnwindProtect,
        protected: vec![BlockId(0)],
        handler: BlockId(handler),
        cleanup,
        catch_tag: None,
        binding_targets: Vec::new(),
        depth: 0,
        parent: None,
    };
    let both = HashSet::from([ValueId(0), ValueId(1)]);
    let parameter_only = HashSet::from([ValueId(0)]);
    for (regions, expected) in [
        (Vec::new(), both),
        (vec![handler_region(1, None)], parameter_only.clone()),
        (vec![handler_region(0, Some(BlockId(1)))], parameter_only),
    ] {
        let mut handled = function(
            &[Ty::Address],
            vec![
                BasicBlock {
                    id: BlockId(0),
                    params: Vec::new(),
                    ops: Vec::new(),
                    terminator: jump(1, &[0]),
                },
                BasicBlock {
                    id: BlockId(1),
                    params: vec![BlockParam {
                        value: ValueId(1),
                        ty: Ty::Word,
                    }],
                    ops: Vec::new(),
                    terminator: Terminator::Return { values: Vec::new() },
                },
            ],
        );
        handled.handler_regions = regions;
        assert_eq!(known(&handled), expected);
    }
}
