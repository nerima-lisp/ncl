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
    /// Give a minor collection the objects with dirty cards as roots, and let it
    /// skip the other old ones.
    pub(super) fn push_remembered(state: &State, live: &mut LiveSet, stack: &mut Vec<usize>) {
        let mut remembered = IndexSet::new(state.objects.len());
        for (index, _) in state.dirty_cards.iter().copied() {
            if state.objects.get(index).is_some_and(|object| object.alive)
                && remembered.insert(index)
            {
                stack.push(index);
            }
        }
        live.remember(remembered);
    }

    /// Give a minor collection the old weak tables as roots: it decides about
    /// their entries, but does not reach a table through old objects it skips.
    ///
    /// They belong on top of the stack. A table that is read after its entry
    /// vector would find the entries already marked as strong references.
    pub(super) fn push_old_weak_tables(state: &State, stack: &mut Vec<usize>) {
        for (index, object) in state.objects.iter().enumerate() {
            if object.alive
                && object.generation >= OLD_GENERATION
                && Self::hash_table_weakness(state, index).is_some()
            {
                stack.push(index);
            }
        }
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
