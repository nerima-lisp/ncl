use super::{Graph, Id, Node, invalid};
use crate::RuntimeError;

type References<'a> = ([Option<Id>; 2], &'a [Id], &'a [(Id, Id)]);

impl Node {
    pub(super) fn references(&self) -> impl Iterator<Item = Id> + '_ {
        let (single, list, pairs): References<'_> = match self {
            Self::Cons(first, second)
            | Self::Ratio(first, second)
            | Self::Complex(first, second) => ([Some(*first), Some(*second)], &[], &[]),
            Self::Vector(parts) => ([None; 2], parts, &[]),
            Self::Pathname(parts) => ([None; 2], parts, &[]),
            Self::Array {
                displacement,
                elements,
                ..
            } => (
                [displacement.map(|(target, _)| target), None],
                elements,
                &[],
            ),
            Self::HashTable {
                rehash_size,
                rehash_threshold,
                entries,
                ..
            } => ([Some(*rehash_size), Some(*rehash_threshold)], &[], entries),
            Self::Instance {
                creation,
                initialization,
            } => ([Some(*creation), *initialization], &[], &[]),
            Self::Nil
            | Self::True
            | Self::Fixnum(_)
            | Self::Character(_)
            | Self::Bignum { .. }
            | Self::Double(_)
            | Self::Symbol { .. }
            | Self::String(_)
            | Self::Package(_) => ([None; 2], &[], &[]),
        };
        single
            .into_iter()
            .flatten()
            .chain(list.iter().copied())
            .chain(pairs.iter().flat_map(|(key, value)| [*key, *value]))
    }
}

impl Graph {
    pub(super) fn validate(&self) -> Result<(), RuntimeError> {
        let valid = |id: Id| usize::try_from(id).is_ok_and(|id| id < self.nodes.len());
        let node = |id: Id| {
            usize::try_from(id)
                .ok()
                .and_then(|index| self.nodes.get(index))
        };
        let integer = |id| matches!(node(id), Some(Node::Fixnum(_) | Node::Bignum { .. }));
        let real = |id| {
            matches!(
                node(id),
                Some(Node::Fixnum(_) | Node::Bignum { .. } | Node::Ratio(..) | Node::Double(_))
            )
        };
        let positive_integer = |id| {
            if let Some(Node::Fixnum(value)) = node(id) {
                *value > 0
            } else if let Some(Node::Bignum { negative, limbs }) = node(id) {
                !negative && limbs.iter().any(|limb| *limb != 0)
            } else {
                false
            }
        };
        if self.forms.iter().copied().any(|id| !valid(id)) {
            return Err(invalid());
        }
        for node in &self.nodes {
            let ok = match node {
                Node::Cons(car, cdr) => valid(*car) && valid(*cdr),
                Node::Ratio(first, second) => integer(*first) && positive_integer(*second),
                Node::Complex(first, second) => real(*first) && real(*second),
                Node::Vector(values) => values.iter().copied().all(valid),
                Node::Array {
                    element_type: _,
                    dimensions,
                    adjustable,
                    fill_pointer,
                    displacement,
                    simple,
                    elements,
                } => {
                    let total = dimensions
                        .iter()
                        .try_fold(1_usize, |n, dim| n.checked_mul(usize::try_from(*dim).ok()?));
                    total == Some(elements.len())
                        && fill_pointer.is_none_or(
                            |fill| matches!(dimensions.as_slice(), [length] if fill <= *length),
                        )
                        && displacement.is_none_or(|(id, _)| valid(id))
                        && (!simple
                            || (dimensions.len() == 1
                                && !adjustable
                                && fill_pointer.is_none()
                                && displacement.is_none()))
                        && elements.iter().copied().all(valid)
                }
                Node::HashTable {
                    rehash_size,
                    rehash_threshold,
                    entries,
                    ..
                } => {
                    real(*rehash_size)
                        && real(*rehash_threshold)
                        && entries
                            .iter()
                            .all(|(key, value)| valid(*key) && valid(*value))
                }
                Node::Pathname(parts) => parts.iter().copied().all(valid),
                Node::Instance {
                    creation,
                    initialization,
                } => valid(*creation) && initialization.is_none_or(valid),
                Node::Nil
                | Node::True
                | Node::Fixnum(_)
                | Node::Character(_)
                | Node::Bignum { .. }
                | Node::Double(_)
                | Node::Symbol { .. }
                | Node::String(_)
                | Node::Package(_) => true,
            };
            if !ok {
                return Err(invalid());
            }
        }
        self.validate_creation_dependencies(&mut 0)?;
        Ok(())
    }

    pub(super) fn validate_creation_dependencies(
        &self,
        visits: &mut usize,
    ) -> Result<(), RuntimeError> {
        let component = self.components(false, visits)?;
        for (index, node) in self.nodes.iter().enumerate() {
            if let Node::Instance { creation, .. } = node {
                let target = usize::try_from(*creation).map_err(|_| invalid())?;
                if component.get(index).ok_or_else(invalid)?
                    == component.get(target).ok_or_else(invalid)?
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }

    /// The strongly connected component of every node, found without recursion
    /// in time proportional to the nodes and references.
    pub(super) fn components(
        &self,
        follow_initialization: bool,
        visits: &mut usize,
    ) -> Result<Vec<usize>, RuntimeError> {
        let count = self.nodes.len();
        let mut edges = vec![Vec::new(); count];
        let mut reverse = vec![Vec::new(); count];
        for (from, node) in self.nodes.iter().enumerate() {
            let skipped = usize::from(
                !follow_initialization
                    && matches!(
                        node,
                        Node::Instance {
                            initialization: Some(_),
                            ..
                        }
                    ),
            );
            let references = node.references().collect::<Vec<_>>();
            for id in references.iter().take(references.len() - skipped) {
                let to = usize::try_from(*id).map_err(|_| invalid())?;
                reverse.get_mut(to).ok_or_else(invalid)?.push(from);
                edges.get_mut(from).ok_or_else(invalid)?.push(to);
                *visits += 1;
            }
        }
        let mut seen = vec![false; count];
        let mut order = Vec::with_capacity(count);
        for start in 0..count {
            let mut stack = vec![(start, false)];
            while let Some((node, finished)) = stack.pop() {
                *visits += 1;
                if finished {
                    order.push(node);
                    continue;
                }
                let visited = seen.get_mut(node).ok_or_else(invalid)?;
                if !*visited {
                    *visited = true;
                    stack.push((node, true));
                    let children = edges.get(node).ok_or_else(invalid)?;
                    stack.extend(children.iter().map(|child| (*child, false)));
                }
            }
        }
        let mut component = vec![usize::MAX; count];
        for start in order.into_iter().rev() {
            let mut stack = vec![start];
            while let Some(node) = stack.pop() {
                *visits += 1;
                let owner = component.get_mut(node).ok_or_else(invalid)?;
                if *owner == usize::MAX {
                    *owner = start;
                    stack.extend(reverse.get(node).ok_or_else(invalid)?.iter().copied());
                }
            }
        }
        Ok(component)
    }
}
