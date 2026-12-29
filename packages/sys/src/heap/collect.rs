use super::{FORWARDED_FLAG, HashMap, Object, PageKind, Weakness, Word};
#[path = "collect/weak_cleanup.rs"]
mod weak_cleanup;
use crate::heap::pages::{PageError, PageRange};
#[path = "collect/live_set.rs"]
mod live_set;
#[path = "collect/reclaim.rs"]
mod reclaim;
#[path = "collect/remembered.rs"]
mod remembered;
#[path = "collect/roots.rs"]
mod roots;
#[path = "collect/weak_mark.rs"]
mod weak_mark;
pub(super) use live_set::LiveSet;
use reclaim::{EvacuationPages, allocate_copy};
#[path = "collect/constants.rs"]
mod constants;
#[path = "collect/finish.rs"]
mod finish;
use constants::{
    HASH_TABLE_COUNT, HASH_TABLE_FREE_HEAD, HASH_TABLE_HIGH_WATER, HASH_TABLE_INDEX, HASH_TABLE_KV,
    HASH_TABLE_MARKER, HASH_TABLE_WEAKNESS, HASH_TABLE_WIDETAG, TOMBSTONE, VECTOR_DATA,
};
#[cfg(feature = "test-support")]
#[path = "collect/test_support.rs"]
mod test_support;

struct HashTableCleanupData {
    weakness: Weakness,
    key_values: usize,
    index_vector: usize,
    marker: u64,
    high_water: usize,
}

#[cfg(target_os = "linux")]
fn probe_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let (_, rest) = stat.rsplit_once(')')?;
    let mut fields = rest.split_whitespace();
    let user = fields.nth(11)?.parse::<u64>().ok()?;
    let system = fields.next()?.parse::<u64>().ok()?;
    user.checked_add(system)
}

#[cfg(target_os = "linux")]
struct ProbeGc(Option<u64>);

#[cfg(target_os = "linux")]
impl Drop for ProbeGc {
    fn drop(&mut self) {
        if let Some(start) = self.0
            && let Some(end) = probe_cpu_ticks()
        {
            eprintln!("DEEP_GC_TICKS {start} {end}");
        }
    }
}

impl super::Heap {
    #[cfg(test)]
    pub(crate) fn collect(&self, full: bool) -> Result<(), PageError> {
        self.collect_with_decommit(full, self.release_surplus_groups())
    }

    pub(crate) fn collect_with_decommit(
        &self,
        full: bool,
        decommit_group: impl FnMut(&mut PageRange, usize) -> Result<(), PageError>,
    ) -> Result<(), PageError> {
        #[cfg(target_os = "linux")]
        let _probe = ProbeGc(std::env::var_os("NCL_DEEP_GC_TRACE").and_then(|_| probe_cpu_ticks()));
        let mut state = self.lock_state();
        self.flush_pending_allocations(&mut state);
        if let Some(error) = state.pending_page_error {
            return Err(error);
        }
        Self::begin_collection_state(&mut state);
        #[cfg(feature = "test-support")]
        if !full
            && self
                .strict_forwarding
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            test_support::assert_remembered_set_is_complete(&state);
        }
        let roots = Self::snapshot_roots(&state);
        let mut live = Self::mark_roots(&mut state, &roots, full);
        Self::move_live_objects(&mut state, &mut live);
        #[cfg(feature = "test-support")]
        let expected_root_words =
            test_support::expected_root_words(&state, &live, &roots.root_slots);
        let finish::CollectionFinish {
            hooks,
            decommit_result,
        } = Self::finish_collection(&mut state, &roots.root_slots, &live, full, decommit_group);
        let available = self.config.dynamic_space_size.saturating_sub(state.used);
        self.available_bytes
            .store(available, std::sync::atomic::Ordering::Release);
        self.pacing.record(available, &state.pages, &state.objects);
        #[cfg(feature = "test-support")]
        test_support::record_root_slot_status(
            self,
            &state,
            &live,
            &roots.root_slots,
            &expected_root_words,
        );
        let compaction_result = state.compact_objects_if_needed();
        let collection_result = decommit_result.and(compaction_result);
        if let Err(error) = collection_result {
            state.pending_page_error = Some(error);
            self.pending_page_error
                .store(true, std::sync::atomic::Ordering::Release);
        }
        let retired = state.managed_code.take_retired();
        drop(state);
        if !retired.is_empty() {
            self.code_retire_epoch
                .fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        drop(retired);
        for hook in hooks {
            hook();
        }
        collection_result
    }

    fn move_live_objects(state: &mut super::State, live: &mut LiveSet) {
        let mut evacuation = EvacuationPages::resume(&state.pages);
        let original_len = state.objects.len();
        for index in 0..original_len {
            let Some(source) = state.objects.get(index) else {
                continue;
            };
            if !live.contains(index) || source.generation >= 2 || source.pinned {
                continue;
            }
            let words = source.words.len();
            let kind = source.kind;
            let widetag = source.widetag;
            let generation = source.survived.saturating_add(1).min(2);
            let survived = source.survived.saturating_add(1);
            let pinned = source.pinned;
            let weak = source.weak;
            let finalizer = source.finalizer;
            let source_pointer = source.words.as_ptr();
            let source_page = state.page_index(source.start);
            let Some((new_address, new_words, page, offset)) = allocate_copy(
                &mut *state,
                &mut evacuation,
                kind,
                generation,
                source_pointer,
                words,
            ) else {
                continue;
            };
            let copy = Object {
                words: new_words,
                start: new_address,
                kind,
                widetag,
                generation,
                survived,
                pinned,
                weak,
                finalizer,
                alive: true,
                forwarded_to: None,
            };
            let new_index = state.objects.len();
            let Some(source) = state.objects.get_mut(index) else {
                continue;
            };
            let Some(metadata) = state.pages.get_mut(page) else {
                continue;
            };
            source.forwarded_to = Some(new_index);
            if let Some(page) = source_page {
                live.note_moved_from(page);
            }
            source.alive = false;
            if source.kind != PageKind::Cons
                && let Some(header) = source.words.first_mut()
            {
                *header |= FORWARDED_FLAG;
                if let Some(discriminant) = source.words.get_mut(1) {
                    *discriminant = 0;
                }
            }
            metadata.add_object_start(offset, new_index);
            metadata.incoming_forwarders.push(index);
            state.objects.push(copy);
            live.insert(new_index);
        }
    }

    fn is_hash_table(state: &super::State, index: usize) -> bool {
        state.objects.get(index).is_some_and(|object| {
            object.widetag == HASH_TABLE_WIDETAG
                && object.kind != PageKind::Cons
                && object.words.first().copied() == Some(u64::from(HASH_TABLE_WIDETAG))
        })
    }
    fn hash_table_weakness(state: &super::State, index: usize) -> Option<Weakness> {
        if !Self::is_hash_table(state, index) {
            return None;
        }
        match Word::from_bits(
            state.objects[index]
                .words
                .get(HASH_TABLE_WEAKNESS)
                .copied()?,
        )
        .as_fixnum()
        {
            Some(1) => Some(Weakness::Key),
            Some(2) => Some(Weakness::Value),
            Some(3) => Some(Weakness::KeyAndValue),
            Some(4) => Some(Weakness::KeyOrValue),
            _ => None,
        }
    }
    /// The entry vector of a hash table.
    fn hash_table_entries(state: &super::State, table: usize) -> Option<usize> {
        let entries = state
            .objects
            .get(table)?
            .words
            .get(HASH_TABLE_KV)
            .copied()?;
        Self::find(state, Word::from_bits(entries))
    }
    fn weak_kv_indices(state: &super::State, live: &LiveSet) -> HashMap<usize, Weakness> {
        let mut result = HashMap::new();
        for index in live.indices() {
            if !state.objects.get(index).is_some_and(|object| object.alive) {
                continue;
            }
            let Some(weakness) = Self::hash_table_weakness(state, index) else {
                continue;
            };
            if let Some(kv) = Self::hash_table_entries(state, index) {
                result.insert(kv, weakness);
            }
        }
        result
    }
    fn clear_dead_hash_table_entries(state: &mut super::State, live: &LiveSet, full: bool) {
        for table in 0..state.objects.len() {
            if !state.objects[table].alive {
                continue;
            }
            let Some(cleanup) = Self::hash_table_cleanup_data(state, table) else {
                continue;
            };
            let mut removed = 0;
            for position in 0..cleanup.high_water {
                removed += usize::from(Self::clear_dead_hash_table_entry(
                    state,
                    (
                        table,
                        cleanup.key_values,
                        cleanup.index_vector,
                        cleanup.marker,
                        cleanup.weakness,
                        position,
                    ),
                    live,
                    full,
                ));
            }
            Self::decrement_hash_table_count(state, table, removed);
            let unused = VECTOR_DATA + cleanup.high_water * 2;
            if let Some(entries) = state.objects.get_mut(cleanup.key_values)
                && let Some(unused) = entries.words.get_mut(unused..)
            {
                unused.fill(cleanup.marker);
            }
        }
    }

    fn hash_table_cleanup_data(state: &super::State, table: usize) -> Option<HashTableCleanupData> {
        let weakness = Self::hash_table_weakness(state, table)?;
        let object = state.objects.get(table)?;
        let key_values = Self::hash_table_entries(state, table)?;
        let index_vector = object
            .words
            .get(HASH_TABLE_INDEX)
            .copied()
            .map(Word::from_bits)
            .and_then(|value| Self::find(state, value))?;
        let marker = object.words.get(HASH_TABLE_MARKER).copied()?;
        let high_water = object
            .words
            .get(HASH_TABLE_HIGH_WATER)
            .copied()
            .map(Word::from_bits)
            .and_then(Word::as_fixnum)
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(0);
        Some(HashTableCleanupData {
            weakness,
            key_values,
            index_vector,
            marker,
            high_water,
        })
    }

    fn clear_dead_hash_table_entry(
        state: &mut super::State,
        entry: (usize, usize, usize, u64, Weakness, usize),
        live: &LiveSet,
        full: bool,
    ) -> bool {
        let (table, kv, index_vector, marker, weakness, position) = entry;
        let key_offset = VECTOR_DATA + position * 2;
        let Some(key_bits) = state.objects[kv].words.get(key_offset).copied() else {
            return false;
        };
        if key_bits == marker {
            return false;
        }
        let Some(value_bits) = state.objects[kv].words.get(key_offset + 1).copied() else {
            return false;
        };
        let key = Word::from_bits(key_bits);
        let value = Word::from_bits(value_bits);
        let key_live = weak_mark::referent_is_live(state, live, full, key);
        let value_live = weak_mark::referent_is_live(state, live, full, value);
        let remove = match weakness {
            Weakness::Key => !key_live,
            Weakness::Value => !value_live,
            Weakness::KeyAndValue => !key_live || !value_live,
            Weakness::KeyOrValue => !key_live && !value_live,
        };
        if remove {
            Self::remove_hash_table_entry(
                state,
                table,
                kv,
                index_vector,
                marker,
                key_offset,
                position,
            )
        } else {
            let relocated_key = Self::relocated_address(state, live, key)
                .map_or(key, |address| Self::relocated_word(key, address))
                .bits();
            let relocated_value = Self::relocated_address(state, live, value)
                .map_or(value, |address| Self::relocated_word(value, address))
                .bits();
            let Some(key_slot) = state.objects[kv].words.get_mut(key_offset) else {
                return false;
            };
            *key_slot = relocated_key;
            let Some(value_slot) = state.objects[kv].words.get_mut(key_offset + 1) else {
                return false;
            };
            *value_slot = relocated_value;
            false
        }
    }

    fn remove_hash_table_entry(
        state: &mut super::State,
        table: usize,
        kv: usize,
        index_vector: usize,
        marker: u64,
        key_offset: usize,
        position: usize,
    ) -> bool {
        let Some(free_head_bits) = state.objects[table]
            .words
            .get(HASH_TABLE_FREE_HEAD)
            .copied()
        else {
            return false;
        };
        let next = Word::from_bits(free_head_bits);
        let free_head = i64::try_from(position).unwrap_or(i64::MAX);
        let Some(index_slot) = state.objects[index_vector]
            .words
            .get_mut(VECTOR_DATA + position)
        else {
            return false;
        };
        *index_slot = Word::fixnum(TOMBSTONE).bits();
        let Some(key_slot) = state.objects[kv].words.get_mut(key_offset) else {
            return false;
        };
        *key_slot = marker;
        let Some(value_slot) = state.objects[kv].words.get_mut(key_offset + 1) else {
            return false;
        };
        *value_slot = next.bits();
        let Some(free_head_slot) = state.objects[table].words.get_mut(HASH_TABLE_FREE_HEAD) else {
            return false;
        };
        *free_head_slot = Word::fixnum(free_head).bits();
        true
    }

    fn decrement_hash_table_count(state: &mut super::State, table: usize, removed: usize) {
        if removed == 0 {
            return;
        }
        let Some(count_bits) = state.objects[table].words.get(HASH_TABLE_COUNT).copied() else {
            return;
        };
        let count = Word::from_bits(count_bits)
            .as_fixnum()
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(0);
        let new_count = i64::try_from(count.saturating_sub(removed)).unwrap_or(0);
        let Some(count_slot) = state.objects[table].words.get_mut(HASH_TABLE_COUNT) else {
            return;
        };
        *count_slot = Word::fixnum(new_count).bits();
    }

    fn clear_dead_weak_and_collect(state: &mut super::State, live: &LiveSet, full: bool) {
        for index in 0..state.objects.len() {
            weak_cleanup::update_weak_slot(state, live, index, full);
        }
        for index in 0..state.objects.len() {
            if live.contains(index) || !state.objects.get(index).is_some_and(|object| object.alive)
            {
                continue;
            }
            if !full && state.objects[index].generation >= 2 {
                continue;
            }
            if let Some((callback, false)) = state.objects[index].finalizer {
                state.finalizers.push((Word::NIL, callback));
                state.objects[index].finalizer = Some((callback, true));
            }
            state.used = state
                .used
                .saturating_sub(state.objects[index].words.len() * 8);
            state.objects[index].alive = false;
        }
    }
}

#[cfg(test)]
#[path = "collect/concurrent_tests.rs"]
mod concurrent_tests;
#[cfg(test)]
#[path = "collect/evacuation_tests.rs"]
mod evacuation_tests;
#[cfg(test)]
#[path = "collect/reclaim_tests.rs"]
mod reclaim_tests;
#[cfg(test)]
#[path = "collect/tests.rs"]
mod tests;
