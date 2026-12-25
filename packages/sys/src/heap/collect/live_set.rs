use crate::heap_state::Object;

const BITS: usize = 8 * size_of::<u64>();

/// The objects one collection keeps, by index into the object table.
///
/// A collection only appends copies to the table, so the index a forwarder names
/// tells whether this collection or an earlier one moved the object.
#[derive(Debug)]
pub(in crate::heap) struct LiveSet {
    bits: Vec<u64>,
    count: usize,
    first_copy: usize,
}

impl LiveSet {
    /// An empty set for a collection that starts with `object_count` records.
    pub(super) fn new(object_count: usize) -> Self {
        Self {
            bits: vec![0; object_count.div_ceil(BITS)],
            count: 0,
            first_copy: object_count,
        }
    }

    /// Add an object and return whether it was absent.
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

    pub(super) const fn len(&self) -> usize {
        self.count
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
