use super::Dominators;
use crate::{BasicBlock, BlockId, Function, FunctionId, Terminator};
use std::collections::{HashMap, HashSet};

type Predecessors = HashMap<BlockId, Vec<BlockId>>;

fn graph(count: u32, edges: &[(u32, u32)]) -> (Function, Predecessors) {
    let function = Function {
        id: FunctionId(0),
        name: "graph".into(),
        params: Vec::new(),
        return_types: Vec::new(),
        blocks: (0..count)
            .map(|id| BasicBlock {
                id: BlockId(id),
                params: Vec::new(),
                ops: Vec::new(),
                terminator: Terminator::Unreachable,
            })
            .collect(),
        locals: Vec::new(),
        constants: Vec::new(),
        handler_regions: Vec::new(),
        debug: Vec::new(),
    };
    let mut predecessors = (0..count)
        .map(|id| (BlockId(id), Vec::new()))
        .collect::<Predecessors>();
    for (source, target) in edges {
        predecessors
            .entry(BlockId(*target))
            .or_default()
            .push(BlockId(*source));
    }
    (function, predecessors)
}

fn reaches(count: u32, edges: &[(u32, u32)], from: u32, without: Option<u32>) -> HashSet<u32> {
    let mut seen = HashSet::new();
    let mut pending = vec![from];
    while let Some(block) = pending.pop() {
        if block < count && Some(block) != without && seen.insert(block) {
            pending.extend(
                edges
                    .iter()
                    .filter(|(source, _)| *source == block)
                    .map(|(_, target)| *target),
            );
        }
    }
    seen
}

#[test]
fn reachable_dominators_match_path_removal_on_generated_graphs() {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |bound: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        u32::try_from(state % u64::from(bound)).unwrap_or(0)
    };
    for _ in 0..500 {
        let count = 1 + random(12);
        let edges = (0..random(2 * count + 1))
            .map(|_| (random(count), random(count)))
            .collect::<Vec<_>>();
        let (function, predecessors) = graph(count, &edges);
        let dominators = Dominators::compute(&function, &predecessors);
        let reachable = reaches(count, &edges, 0, None);
        for target in reachable.iter().copied() {
            for candidate in 0..count {
                let expected = reachable.contains(&candidate)
                    && !reaches(count, &edges, 0, Some(candidate)).contains(&target);
                assert_eq!(
                    dominators.dominates(BlockId(candidate), BlockId(target)),
                    expected,
                    "{candidate} over {target} in {edges:?}"
                );
            }
        }
        let tree = dominators.tree();
        for target in 0..count {
            let parents = tree
                .iter()
                .filter(|(_, children)| children.contains(&BlockId(target)))
                .map(|(parent, _)| parent.0)
                .collect::<Vec<_>>();
            // The immediate dominator is the strict dominator that every other
            // strict dominator also dominates.
            let strict = (0..count)
                .filter(|other| *other != target)
                .filter(|other| dominators.dominates(BlockId(*other), BlockId(target)))
                .collect::<Vec<_>>();
            let expected = strict
                .iter()
                .copied()
                .filter(|nearest| {
                    reachable.contains(&target)
                        && strict
                            .iter()
                            .all(|other| dominators.dominates(BlockId(*other), BlockId(*nearest)))
                })
                .collect::<Vec<_>>();
            assert_eq!(parents, expected, "parent of {target} in {edges:?}");
        }
    }
}

#[test]
fn unreachable_blocks_keep_their_own_dominators() {
    let (function, predecessors) = graph(6, &[(0, 1), (2, 1), (2, 3), (4, 5), (5, 4)]);
    let dominators = Dominators::compute(&function, &predecessors);

    assert!(dominators.dominates(BlockId(0), BlockId(1)));
    assert!(!dominators.dominates(BlockId(2), BlockId(1)));
    assert!(dominators.dominates(BlockId(2), BlockId(2)));
    assert!(dominators.dominates(BlockId(2), BlockId(3)));
    assert!(!dominators.dominates(BlockId(0), BlockId(3)));
    assert!(dominators.dominates(BlockId(0), BlockId(4)));
    assert!(dominators.dominates(BlockId(4), BlockId(5)));
}

#[test]
fn unknown_blocks_dominate_nothing() {
    let (function, predecessors) = graph(1, &[]);
    let dominators = Dominators::compute(&function, &predecessors);

    assert!(!dominators.dominates(BlockId(0), BlockId(7)));
    assert!(!dominators.dominates(BlockId(7), BlockId(0)));
}

#[test]
fn long_diamond_chain_is_solved() {
    let diamonds = 1_500;
    let edges = (0..diamonds)
        .flat_map(|index| {
            let top = 3 * index;
            [
                (top, top + 1),
                (top, top + 2),
                (top + 1, top + 3),
                (top + 2, top + 3),
            ]
        })
        .collect::<Vec<_>>();
    let last = 3 * diamonds;
    let (function, predecessors) = graph(last + 1, &edges);
    let dominators = Dominators::compute(&function, &predecessors);

    assert!(dominators.dominates(BlockId(3), BlockId(last)));
    assert!(!dominators.dominates(BlockId(1), BlockId(last)));
    assert!(!dominators.dominates(BlockId(last), BlockId(3)));
}
