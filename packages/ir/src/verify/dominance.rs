use crate::{BlockId, Function};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[cfg(test)]
#[path = "dominance_tests.rs"]
mod dominance_tests;

const ROW_WORD_BITS: usize = 64;

/// Dominator sets of one function, stored as one bit row per block.
pub(super) struct Dominators {
    numbers: HashMap<BlockId, usize>,
    rows: Vec<Vec<u64>>,
}

impl Dominators {
    /// Solves the dominance equations for `function`.
    ///
    /// `predecessors` may only name blocks of `function`. A reachable block
    /// ignores its unreachable predecessors, and a block without predecessors
    /// is dominated only by itself.
    pub(super) fn compute(
        function: &Function,
        predecessors: &HashMap<BlockId, Vec<BlockId>>,
    ) -> Self {
        let mut numbers = HashMap::new();
        let mut ids = Vec::new();
        for block in &function.blocks {
            if let Entry::Vacant(entry) = numbers.entry(block.id) {
                entry.insert(ids.len());
                ids.push(block.id);
            }
        }
        let incoming = ids
            .iter()
            .map(|id| {
                predecessors
                    .get(id)
                    .into_iter()
                    .flatten()
                    .filter_map(|predecessor| numbers.get(predecessor).copied())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let rows = solve(&incoming);
        Self { numbers, rows }
    }

    /// Reports whether every path from the entry to `block` passes `dominator`.
    pub(super) fn dominates(&self, dominator: BlockId, block: BlockId) -> bool {
        let (Some(column), Some(row)) = (self.numbers.get(&dominator), self.numbers.get(&block))
        else {
            return false;
        };
        self.rows
            .get(*row)
            .and_then(|row| row.get(column / ROW_WORD_BITS))
            .is_some_and(|word| word & (1 << (column % ROW_WORD_BITS)) != 0)
    }
}

fn solve(incoming: &[Vec<usize>]) -> Vec<Vec<u64>> {
    let (order, reachable) = reverse_postorder(incoming);
    let words = incoming.len().div_ceil(ROW_WORD_BITS);
    let mut rows = vec![vec![u64::MAX; words]; incoming.len()];
    let mut next = vec![0; words];
    loop {
        let mut changed = false;
        for block in order.iter().copied() {
            let predecessors = incoming.get(block).map(Vec::as_slice).unwrap_or_default();
            if block == 0 || predecessors.is_empty() {
                next.fill(0);
            } else {
                next.fill(u64::MAX);
                for predecessor in predecessors {
                    if reachable.get(*predecessor) != reachable.get(block) {
                        continue;
                    }
                    for (word, other) in next
                        .iter_mut()
                        .zip(rows.get(*predecessor).into_iter().flatten())
                    {
                        *word &= other;
                    }
                }
            }
            if let Some(word) = next.get_mut(block / ROW_WORD_BITS) {
                *word |= 1 << (block % ROW_WORD_BITS);
            }
            if let Some(row) = rows.get_mut(block)
                && *row != next
            {
                row.copy_from_slice(&next);
                changed = true;
            }
        }
        if !changed {
            return rows;
        }
    }
}

/// Orders blocks so that forward edges precede their targets, starting at the
/// entry block 0, and marks the blocks that the entry reaches.
fn reverse_postorder(incoming: &[Vec<usize>]) -> (Vec<usize>, Vec<bool>) {
    let mut successors = vec![Vec::new(); incoming.len()];
    for (target, predecessors) in incoming.iter().enumerate() {
        for predecessor in predecessors {
            if let Some(targets) = successors.get_mut(*predecessor) {
                targets.push(target);
            }
        }
    }
    let mut order = Vec::with_capacity(incoming.len());
    let mut visited = vec![false; incoming.len()];
    let mut reachable = Vec::new();
    for root in 0..incoming.len() {
        let mut stack = vec![(root, 0)];
        while let Some((block, position)) = stack.pop() {
            if position == 0
                && visited
                    .get_mut(block)
                    .is_none_or(|seen| std::mem::replace(seen, true))
            {
                continue;
            }
            if let Some(target) = successors.get(block).and_then(|next| next.get(position)) {
                stack.push((block, position + 1));
                stack.push((*target, 0));
            } else {
                order.push(block);
            }
        }
        if root == 0 {
            reachable.clone_from(&visited);
        }
    }
    order.reverse();
    (order, reachable)
}
