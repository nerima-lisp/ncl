use crate::heap_state::Object;

const BITS: usize = 64;

/// The generation that only a full collection reads and frees.
pub(super) const OLD_GENERATION: u8 = 2;

/// A set of indices into the object table.
#[derive(Debug)]
pub(super) struct IndexSet {
    bits: Vec<u64>,
    count: usize,
}

impl IndexSet {
    /// An empty set with room for the indices below `object_count`.
    pub(super) fn new(object_count: usize) -> Self {
        Self {
            bits: vec![0; object_count.div_ceil(BITS)],
            count: 0,
        }
    }

    /// Add an index and return whether it was absent.
    pub(super) fn insert(&mut self, index: usize) -> bool {
        let position = index / BITS;
        if position >= self.bits.len() {
            self.bits.resize(position + 1, 0);
        }
        let mask = 1_u64 << (index % BITS);
        let Some(bits) = self.bits.get_mut(position) else {
            return false;
        };
        let absent = *bits & mask == 0;
        *bits |= mask;
        self.count += usize::from(absent);
        absent
    }

    pub(super) fn contains(&self, index: usize) -> bool {
        self.bits
            .get(index / BITS)
            .is_some_and(|bits| bits & (1_u64 << (index % BITS)) != 0)
    }

    /// The members in ascending order.
    pub(super) fn indices(&self) -> impl Iterator<Item = usize> {
        self.bits.iter().enumerate().flat_map(|(position, bits)| {
            let bits = *bits;
            (0..BITS)
                .filter(move |bit| bits & (1_u64 << bit) != 0)
                .map(move |bit| position * BITS + bit)
        })
    }
}

/// The objects one collection keeps, by index into the object table.
///
/// A collection only appends copies to the table, so the index a forwarder names
/// tells whether this collection or an earlier one moved the object.
///
/// A minor collection also keeps every old object. It adds the ones it reaches,
/// but reads only those in the remembered set.
#[derive(Debug)]
pub(in crate::heap) struct LiveSet {
    members: IndexSet,
    remembered: Option<IndexSet>,
    first_copy: usize,
    moved_from: Vec<bool>,
}

impl LiveSet {
    /// An empty set for a collection that starts with `object_count` records.
    pub(super) fn new(object_count: usize) -> Self {
        Self {
            members: IndexSet::new(object_count),
            remembered: None,
            first_copy: object_count,
            moved_from: Vec::new(),
        }
    }

    /// Let this minor collection skip the old objects outside `remembered`.
    pub(super) fn remember(&mut self, remembered: IndexSet) {
        self.remembered = Some(remembered);
    }

    /// Whether this collection leaves the words of `object` unread: it is old
    /// and refers to nothing younger, and old objects stay where they are.
    pub(super) fn is_settled(&self, index: usize, object: &Object) -> bool {
        object.generation >= OLD_GENERATION
            && index < self.first_copy
            && self
                .remembered
                .as_ref()
                .is_some_and(|remembered| !remembered.contains(index))
    }

    /// Add an object and return whether it was absent.
    pub(super) fn insert(&mut self, index: usize) -> bool {
        self.members.insert(index)
    }

    pub(super) fn contains(&self, index: usize) -> bool {
        self.members.contains(index)
    }

    /// Record that this collection moved an object away from `page`.
    pub(super) fn note_moved_from(&mut self, page: usize) {
        if page >= self.moved_from.len() {
            self.moved_from.resize(page + 1, false);
        }
        if let Some(moved) = self.moved_from.get_mut(page) {
            *moved = true;
        }
    }

    /// Whether this collection moved any object away from `page`. A word that
    /// refers to another page keeps its address.
    pub(super) fn moved_from(&self, page: Option<usize>) -> bool {
        page.and_then(|page| self.moved_from.get(page))
            .is_some_and(|moved| *moved)
    }

    pub(super) const fn len(&self) -> usize {
        self.members.count
    }

    /// The members in ascending order.
    pub(super) fn indices(&self) -> impl Iterator<Item = usize> {
        self.members.indices()
    }

    /// The index of the first record this collection appends.
    pub(super) const fn first_copy(&self) -> usize {
        self.first_copy
    }

    /// The record this collection copied `object` to, if it moved the object.
    pub(in crate::heap) fn copy_of(&self, object: &Object) -> Option<usize> {
        object.forwarded_to.filter(|copy| *copy >= self.first_copy)
    }
}

#[cfg(test)]
mod tests {
    use super::LiveSet;

    #[test]
    fn members_are_kept_across_word_boundaries_and_growth() {
        let mut live = LiveSet::new(65);
        for index in [64, 0, 63, 200] {
            assert!(!live.contains(index));
            assert!(live.insert(index));
            assert!(live.contains(index));
        }
        assert!(!live.insert(63), "a second insert finds the member");

        assert_eq!(live.len(), 4);
        assert_eq!(live.indices().collect::<Vec<_>>(), vec![0, 63, 64, 200]);
        assert!(!live.contains(1));
        assert!(!live.contains(65));
        assert!(!live.contains(10_000));
    }
}
