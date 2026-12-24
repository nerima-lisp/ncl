//! Lookup of a value's location without a scan of every location.

use std::collections::HashMap;

use ncl_ir::ValueId;

use super::{Allocation, Location};

/// The position of each value's first entry in [`Allocation::locations`].
///
/// The entries stay editable and in no promised order, so a position is only a
/// hint: a lookup checks it against the current entries and otherwise scans.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LocationIndex(HashMap<ValueId, usize>);

impl LocationIndex {
    pub(super) fn new(locations: &[(ValueId, Location)]) -> Self {
        let mut positions = HashMap::with_capacity(locations.len());
        for (position, (value, _)) in locations.iter().enumerate() {
            positions.entry(*value).or_insert(position);
        }
        Self(positions)
    }
}

impl Allocation {
    #[must_use]
    pub fn location(&self, value: ValueId) -> Option<Location> {
        self.location_index
            .0
            .get(&value)
            .and_then(|position| self.locations.get(*position))
            .filter(|(id, _)| *id == value)
            .or_else(|| self.locations.iter().find(|(id, _)| *id == value))
            .map(|(_, location)| *location)
    }
}

#[cfg(test)]
#[path = "regalloc_locations_test.rs"]
mod tests;
