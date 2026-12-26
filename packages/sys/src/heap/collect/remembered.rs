//! The old objects that a minor collection has to read.
//!
//! Between collections, `State::dirty_cards` names every old object that refers
//! to a younger one. A store adds its owner through the write barrier. A
//! collection adds the objects it promotes and drops those whose references have
//! all grown old. Old objects never move, so the rest need neither marking nor
//! relocation in a minor collection.

use super::super::{CARD_SIZE, Heap, Object, State, Word};
use super::live_set::{IndexSet, LiveSet, OLD_GENERATION};
use crate::heap::scan::Layouts;

impl Heap {
    /// The weak tables of every generation, dead ones included.
    pub(super) fn weak_tables(state: &State) -> Vec<usize> {
        (0..state.objects.len())
            .filter(|index| state.objects.get(*index).is_some_and(|object| object.alive))
            .filter(|index| Self::hash_table_weakness(state, *index).is_some())
            .collect()
    }

    /// Give a minor collection the objects with dirty cards as roots, and let it
    /// skip the other old ones.
    ///
    /// Return the entry vectors of `weak_tables` among them instead of pushing
    /// them. A vector that is read before its table would mark the entries as
    /// strong references, and the table may still be reached last of all.
    pub(super) fn push_remembered(
        state: &State,
        weak_tables: &[usize],
        live: &mut LiveSet,
        stack: &mut Vec<usize>,
    ) -> Vec<usize> {
        let mut remembered = IndexSet::new(state.objects.len());
        for (index, _) in state.dirty_cards.iter().copied() {
            if state.objects.get(index).is_some_and(|object| object.alive) {
                remembered.insert(index);
            }
        }
        let mut withheld = IndexSet::new(state.objects.len());
        for table in weak_tables.iter().copied() {
            if let Some(entries) = Self::hash_table_entries(state, table)
                && remembered.contains(entries)
            {
                withheld.insert(entries);
            }
        }
        stack.extend(
            remembered
                .indices()
                .filter(|index| !withheld.contains(*index)),
        );
        live.remember(remembered);
        withheld.indices().collect()
    }

    /// Give a minor collection the old ones of `weak_tables` as roots: it decides
    /// about their entries, but does not reach a table through old objects it
    /// skips.
    ///
    /// They belong on top of the stack, because another root can name an entry
    /// vector directly.
    pub(super) fn push_old_tables(state: &State, weak_tables: &[usize], stack: &mut Vec<usize>) {
        stack.extend(weak_tables.iter().copied().filter(|index| {
            state
                .objects
                .get(*index)
                .is_some_and(|object| object.generation >= OLD_GENERATION)
        }));
    }

    /// Restore the remembered set once every word names the final place of its
    /// referent. The collection may have written the marker of a weak table into
    /// any of the `weak_entries` vectors.
    pub(super) fn refresh_remembered(
        state: &mut State,
        live: &LiveSet,
        layouts: &Layouts,
        weak_entries: impl Iterator<Item = usize>,
    ) {
        let mut read = IndexSet::new(state.objects.len());
        let mut kept = IndexSet::new(state.objects.len());
        for (index, _) in state.dirty_cards.iter().copied() {
            if read.insert(index)
                && let Some(object) = state.objects.get(index)
                && object.alive
                && object.generation > 0
                && (object.generation < OLD_GENERATION
                    || Self::refers_to_young(state, layouts, object))
            {
                kept.insert(index);
            }
        }
        let found: Vec<_> = (live.first_copy()..state.objects.len())
            .chain(weak_entries)
            .filter_map(|index| Some((index, state.objects.get(index)?)))
            .filter(|(index, object)| {
                object.alive
                    && object.generation >= OLD_GENERATION
                    && !kept.contains(*index)
                    && Self::refers_to_young(state, layouts, object)
            })
            .map(|(index, object)| (index, object.start / CARD_SIZE))
            .collect();
        state.dirty_cards.retain(|(index, _)| kept.contains(*index));
        state.dirty_cards.extend(found);
    }

    fn refers_to_young(state: &State, layouts: &Layouts, object: &Object) -> bool {
        Self::young_references(state, layouts, object)
            .next()
            .is_some()
    }

    /// The records of younger objects that `object` refers to strongly.
    pub(super) fn young_references<'a>(
        state: &'a State,
        layouts: &'a Layouts,
        object: &'a Object,
    ) -> impl Iterator<Item = usize> + 'a {
        layouts
            .reference_words(object)
            .filter(|slot| *slot != 1 || object.weak.is_none())
            .filter_map(|slot| object.words.get(slot).copied().map(Word::from_bits))
            .filter_map(|value| Self::find(state, value))
            .filter(|index| {
                state
                    .objects
                    .get(*index)
                    .is_some_and(|referent| referent.generation < OLD_GENERATION)
            })
    }
}

#[cfg(test)]
#[path = "remembered_tests.rs"]
mod tests;
