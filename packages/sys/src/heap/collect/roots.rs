use super::super::Word;
use super::LiveSet;
use super::weak_mark::WeakMarkContext;
use crate::heap::scan::Layouts;
use std::collections::HashMap;

pub(super) struct RootSnapshot {
    pub(super) root_slots: Vec<*mut Word>,
    pub(super) conservative_values: Vec<Word>,
    pub(super) frame_values: Vec<Word>,
    pub(super) code_words: Vec<Word>,
}

impl super::super::Heap {
    pub(super) fn begin_collection_state(state: &mut super::super::State) {
        state.gc_epoch = state.gc_epoch.wrapping_add(1);
        for page in &mut state.pages {
            page.pinned = false;
            page.evacuation &= page.generation == 2;
        }
        for object in &mut state.objects {
            object.pinned = false;
        }
        let registered_threads = state.threads.clone();
        for thread in registered_threads {
            // SAFETY: collection is stop-the-world and registered threads remain live.
            unsafe {
                let owner = thread.addr();
                for page in &mut state.pages {
                    if page.owner == Some(owner) {
                        page.owner = None;
                    }
                }
                (*thread).header_tlab_page = None;
                (*thread).cons_tlab_page = None;
                (*thread).header_tlab_start = None;
                (*thread).cons_tlab_start = None;
                (*thread).tlab_bump = 0;
                (*thread).tlab_limit = 0;
                (*thread).cons_tlab_bump = 0;
                (*thread).cons_tlab_limit = 0;
                (*thread).reset_allocation_log();
            }
        }
    }

    pub(super) fn snapshot_roots(state: &super::super::State) -> RootSnapshot {
        let mut root_slots = state.roots.clone();
        let mut conservative_values = Vec::new();
        let mut frame_values = Vec::new();
        let mut code_words = Vec::new();
        for thread in state.threads.iter().copied() {
            // SAFETY: registered thread pointers remain valid until unregister_thread.
            unsafe {
                root_slots.extend((*thread).roots.iter().copied());
                // The multiple-value return area (used both for ordinary
                // multi-value returns and, while a non-local exit is
                // propagating, for the `catch` tag and thrown value) is a
                // fixed field on `Thread`, not something callers register
                // through `push_root`; only its live prefix (`mv_count`)
                // holds meaningful words.
                let mv_live = (*thread).mv_count();
                let mv_base: *mut Word = core::ptr::addr_of_mut!((*thread).mv).cast();
                for index in 0..mv_live.min(crate::MULTIPLE_VALUE_AREA_WORDS) {
                    root_slots.push(mv_base.add(index));
                }
                let snapshot = (*thread).conservative_snapshot();
                conservative_values.extend(snapshot);
                let mut values = Vec::new();
                if (*thread).has_native_frame_snapshot() {
                    let _ = (*thread).scan_native_frame(&state.code_registry, |value| {
                        values.push(value);
                        value
                    });
                } else {
                    let _ = crate::scan_frame_chain_with_registry(
                        &mut (*thread).frame_chain,
                        0,
                        &state.code_registry,
                        &mut (*thread).frame_registers,
                        |value| {
                            values.push(value);
                            value
                        },
                    );
                }
                frame_values.extend(values);
                code_words.extend((*thread).frame_chain.iter().copied());
                code_words.extend((*thread).frame_registers.iter().copied());
            }
        }
        RootSnapshot {
            root_slots,
            conservative_values,
            frame_values,
            code_words,
        }
    }

    pub(super) fn mark_roots(
        state: &mut super::super::State,
        roots: &RootSnapshot,
        full: bool,
    ) -> LiveSet {
        let mut live = LiveSet::new(state.objects.len());
        let mut stack = Vec::new();
        let mut weak_kv = HashMap::new();
        let mut pending_weak_tables = Vec::new();
        let mut conservative_indices = Vec::new();
        for value in roots.conservative_values.iter().copied() {
            let Some(index) = Self::find_conservative(state, value) else {
                continue;
            };
            let page = state
                .objects
                .get(index)
                .and_then(|object| state.page_index(object.start));
            if let Some(page) = page
                && let Some(metadata) = state.pages.get_mut(page)
            {
                metadata.pinned = true;
                let indices = metadata
                    .object_starts
                    .iter()
                    .map(|(_, index)| *index)
                    .collect::<Vec<_>>();
                for object_index in indices {
                    if let Some(object) = state.objects.get_mut(object_index)
                        && object.alive
                    {
                        object.pinned = true;
                    }
                }
            }
            conservative_indices.push(index);
        }
        let (weak_tables, weak_entries) = if full {
            (Vec::new(), Vec::new())
        } else {
            let tables = Self::weak_tables(state);
            let entries = Self::push_remembered(state, &tables, &mut live, &mut stack);
            (tables, entries)
        };
        for root in roots.root_slots.iter().copied() {
            if !root.is_null() {
                // SAFETY: registered root slots outlive registration.
                let value = unsafe { *root };
                if let Some(index) = Self::find(state, value) {
                    stack.push(index);
                }
            }
        }
        stack.extend(conservative_indices);
        for value in roots.frame_values.iter().copied() {
            if let Some(index) = Self::find(state, value) {
                stack.push(index);
            }
        }
        for value in roots.conservative_values.iter().chain(&roots.code_words) {
            for owner in state.managed_code.owners_of_pc(value.bits()) {
                if let Some(index) = Self::find(state, owner) {
                    stack.push(index);
                }
            }
        }
        // Code is released only by a full collection that read every stack. A
        // minor one does not trace old objects to their young `CODE` objects,
        // and an unread stack can hold the only return address into a range.
        let releases_code = full
            && state.threads.iter().all(|thread| {
                // SAFETY: registered thread pointers remain valid until unregister_thread.
                unsafe { (**thread).scanned_stack().is_some() }
            });
        if !releases_code {
            for (_, owner) in state.managed_code.owners() {
                if let Some(index) = Self::find(state, owner) {
                    stack.push(index);
                }
            }
        }
        Self::push_old_tables(state, &weak_tables, &mut stack);
        let mut mark = WeakMarkContext {
            state,
            layouts: &Layouts::of(state),
            full,
            live: &mut live,
            stack: &mut stack,
            weak_kv: &mut weak_kv,
            pending: &mut pending_weak_tables,
        };
        mark.drain_with(weak_entries);
        live
    }
}
