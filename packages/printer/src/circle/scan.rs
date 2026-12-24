//! The scan that finds the objects to label.

use std::collections::{HashMap, HashSet};

use ncl_object::{ObjectRef, Runtime, ThreadContext, Word, array_dimensions, classify_object};

use super::{children, labelable, reaches_itself};
use crate::cons::abbreviation;
use crate::options::{CircleSharingMode, NonNegative, PrintOptions};

/// The objects that printing `root` meets more than once, in the order it first
/// meets them. Elements that a length limit hides do not count.
///
/// `known` holds the addresses of the objects that already have a label.
pub fn shared_objects(
    ctx: &ThreadContext,
    runtime: &Runtime,
    root: Word,
    options: &PrintOptions,
    known: &HashSet<usize>,
) -> Vec<Word> {
    let mut scan = Scan {
        ctx,
        runtime,
        options,
        known,
        counts: HashMap::new(),
        positions: HashMap::new(),
        shared: HashSet::new(),
    };
    scan.count(root);
    scan.in_print_order(root)
}

struct Scan<'a> {
    ctx: &'a ThreadContext,
    runtime: &'a Runtime,
    options: &'a PrintOptions,
    known: &'a HashSet<usize>,
    counts: HashMap<usize, usize>,
    /// The lowest position in a list at which each object prints.
    positions: HashMap<usize, usize>,
    shared: HashSet<usize>,
}

impl Scan<'_> {
    /// Count the occurrences that print.
    ///
    /// A labelled tail prints as a new list, so a label can bring hidden
    /// elements into the output. Such an object is visited again from its lower
    /// position. Positions only go down, so the visits end.
    fn count(&mut self, root: Word) {
        let mut stack = vec![(root, 0, true)];
        while let Some((object, position, is_new)) = stack.pop() {
            if !labelable(self.ctx, object) {
                continue;
            }
            let address = object.address();
            if is_new {
                self.add_occurrence(object);
            }
            let position = if self.is_labelled(address) {
                0
            } else {
                position
            };
            let previous = self.positions.get(&address).copied();
            if previous.is_some_and(|previous| previous <= position) {
                continue;
            }
            self.positions.insert(address, position);
            let counted = previous.map_or(0, |previous| self.visible(object, previous).len());
            stack.extend(
                self.visible(object, position)
                    .into_iter()
                    .enumerate()
                    .map(|(index, (child, position))| (child, position, index >= counted))
                    .rev(),
            );
        }
    }

    fn is_labelled(&self, address: usize) -> bool {
        self.shared.contains(&address) || self.known.contains(&address)
    }

    fn add_occurrence(&mut self, object: Word) {
        let count = self.counts.entry(object.address()).or_insert(0);
        *count += 1;
        let only_cycles = matches!(
            self.options.circle_sharing_mode(),
            CircleSharingMode::OnlyShared
        );
        if *count == 2 && (!only_cycles || reaches_itself(self.ctx, self.runtime, object)) {
            self.shared.insert(object.address());
        }
    }

    fn in_print_order(&self, root: Word) -> Vec<Word> {
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![root];
        while let Some(object) = stack.pop() {
            let address = object.address();
            let Some(position) = self.positions.get(&address) else {
                continue;
            };
            if !labelable(self.ctx, object) || !seen.insert(address) {
                continue;
            }
            if self.shared.contains(&address) {
                order.push(object);
            }
            stack.extend(
                self.visible(object, *position)
                    .into_iter()
                    .map(|(child, _)| child)
                    .rev(),
            );
        }
        order
    }

    /// The children of `object` that print when `object` is at `position`, each
    /// with its own position. A lower position only adds children at the end.
    fn visible(&self, object: Word, position: usize) -> Vec<(Word, usize)> {
        let children = children(self.ctx, self.runtime, object);
        if let (true, &[head, tail]) = (object.is_cons(), children.as_slice()) {
            return self.visible_in_list(object, head, tail, position);
        }
        let children = children.into_iter().map(|child| (child, 0));
        let length = self.length();
        if matches!(classify_object(self.ctx, object), ObjectRef::Structure(_)) {
            return children.take(length.unwrap_or(usize::MAX)).collect();
        }
        if !self.options.array() {
            return Vec::new();
        }
        let limit = self
            .options
            .vector_length()
            .map(NonNegative::get)
            .or(length);
        let dimensions = array_dimensions(self.ctx, object)
            .ok()
            .filter(|dimensions| dimensions.len() != 1);
        children
            .enumerate()
            .filter(|(index, _)| {
                limit.is_none_or(|limit| {
                    dimensions.as_deref().map_or(*index < limit, |dimensions| {
                        every_subscript_below(dimensions, *index, limit)
                    })
                })
            })
            .map(|(_, child)| child)
            .collect()
    }

    fn visible_in_list(
        &self,
        list: Word,
        head: Word,
        tail: Word,
        position: usize,
    ) -> Vec<(Word, usize)> {
        let Some(length) = self.length() else {
            return vec![(head, 0), (tail, 0)];
        };
        if position == 0 && matches!(abbreviation(self.ctx, list), Ok(Some(_))) {
            let mut visible = vec![(head, 0), (tail, 0)];
            if length == 0 {
                visible.extend(
                    children(self.ctx, self.runtime, tail)
                        .first()
                        .map(|quoted| (*quoted, 0)),
                );
            }
            return visible;
        }
        if position >= length {
            return Vec::new();
        }
        let next = position + 1;
        if tail.is_cons() && next >= length && !self.is_labelled(tail.address()) {
            return vec![(head, 0)];
        }
        vec![(head, 0), (tail, next)]
    }

    fn length(&self) -> Option<usize> {
        self.options.length().map(NonNegative::get)
    }
}

/// Whether each subscript of the element at the row-major `index` is below
/// `limit`.
fn every_subscript_below(dimensions: &[usize], index: usize, limit: usize) -> bool {
    let mut rest = index;
    dimensions.iter().rev().all(|dimension| {
        let subscript = rest.checked_rem(*dimension);
        rest = rest.checked_div(*dimension).unwrap_or(0);
        subscript.is_some_and(|subscript| subscript < limit)
    })
}
