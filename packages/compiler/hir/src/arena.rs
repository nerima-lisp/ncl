use std::marker::PhantomData;

use crate::ids::{ArenaIndex, FormId, IdError, TypeId};

/// Converts an index from an identity already validated against its arena.
///
/// Valid arena indices originate as `usize` slots and therefore fit the target pointer width.
#[inline]
pub(crate) const fn validated_index_to_usize(index: u32) -> usize {
    #[cfg(target_pointer_width = "16")]
    {
        let [low, high, _, _] = index.to_le_bytes();
        usize::from_le_bytes([low, high])
    }
    #[cfg(target_pointer_width = "32")]
    {
        usize::from_le_bytes(index.to_le_bytes())
    }
    #[cfg(target_pointer_width = "64")]
    {
        let [first, second, third, fourth] = index.to_le_bytes();
        usize::from_le_bytes([first, second, third, fourth, 0, 0, 0, 0])
    }
}

/// A typed, append-only arena tied to one form or compilation-unit identity.
#[derive(Debug)]
pub struct Arena<T, I: ArenaIndex> {
    owner: I::Owner,
    values: Vec<T>,
    index_type: PhantomData<fn() -> I>,
}

impl<T, I: ArenaIndex> Arena<T, I> {
    /// Creates an empty arena for the specified owner.
    #[must_use]
    pub fn new(owner: I::Owner) -> Self {
        Self {
            owner,
            values: Vec::new(),
            index_type: PhantomData,
        }
    }

    /// Returns the identity that owns this arena.
    #[must_use]
    pub const fn owner(&self) -> I::Owner {
        self.owner
    }

    /// Appends a value and returns its typed index.
    ///
    /// # Errors
    ///
    /// Returns `IdError::IndexOverflow` if the next index does not fit in `u32`.
    pub fn allocate(&mut self, value: T) -> Result<I, IdError> {
        let id = I::try_from_index(self.owner, self.values.len())?;
        self.values.push(value);
        Ok(id)
    }

    /// Looks up a value when `id` belongs to this arena and is in bounds.
    #[must_use]
    pub fn get(&self, id: I) -> Option<&T> {
        if id.owner() != self.owner {
            return None;
        }

        let index = usize::try_from(id.index()).ok()?;
        self.values.get(index)
    }

    /// Looks up a mutable value when `id` belongs to this arena and is in bounds.
    #[must_use]
    pub fn get_mut(&mut self, id: I) -> Option<&mut T> {
        if id.owner() != self.owner {
            return None;
        }

        let index = usize::try_from(id.index()).ok()?;
        self.values.get_mut(index)
    }

    /// Returns an entry using a slot retained by a validated identity from this arena.
    #[expect(
        clippy::indexing_slicing,
        reason = "validated identities retain existing slots in this append-only arena"
    )]
    pub(crate) fn get_by_validated_slot(&self, slot: usize) -> &T {
        // check-added-lines: allow(index) callers validate the owning identity before lookup
        &self.values[slot]
    }

    /// Returns a mutable entry using a slot retained by a validated identity from this arena.
    #[expect(
        clippy::indexing_slicing,
        reason = "validated identities retain existing slots in this append-only arena"
    )]
    pub(crate) fn get_mut_by_validated_slot(&mut self, slot: usize) -> &mut T {
        // check-added-lines: allow(index) callers validate the owning identity before lookup
        &mut self.values[slot]
    }

    /// Returns the number of allocated entries for checked range construction.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.values.len()
    }

    /// Returns whether this arena has allocated any identities.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Iterates over entries with their zero-based arena indices.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &T)> {
        self.values.iter().enumerate()
    }

    /// Consumes the arena and returns its values in allocation order.
    #[must_use]
    pub fn into_values(self) -> Vec<T> {
        self.values
    }
}

impl<T> Arena<T, TypeId> {
    pub(crate) fn with_type_seeds(form: FormId, first: T, second: T) -> (Self, TypeId, TypeId) {
        let first_id = TypeId::from_u32_index(form, 0);
        let second_id = TypeId::from_u32_index(form, 1);
        let arena = Self {
            owner: form,
            values: vec![first, second],
            index_type: PhantomData,
        };
        (arena, first_id, second_id)
    }
}
