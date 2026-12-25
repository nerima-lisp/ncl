use super::super::{HeapWords, PageKind};
use crate::heap::pacing::DEFAULT_COLLECTION_INTERVAL;
use crate::heap::{LOGICAL_PAGE_SIZE, PageError, PageRange};
use crate::heap_state::PageMetadata;
use core::ptr::NonNull;
use std::sync::atomic::Ordering;

/// The pages one collection copies survivors to.
///
/// Each kind and generation has one page being filled. A copy that does not fit
/// there opens the lowest free page instead, so finding room does not search the
/// heap for every object. The closed page loses less than one `LARGE_OBJECT`.
#[derive(Debug, Default)]
pub(super) struct EvacuationPages {
    open: [Option<usize>; 4],
    /// No page below this one is free. Copying takes pages and frees none.
    lowest_free: usize,
}

impl EvacuationPages {
    /// Continue with the emptiest page that earlier collections left for each
    /// kind and generation.
    pub(super) fn resume(pages: &[PageMetadata]) -> Self {
        let mut evacuation = Self::default();
        for (page, metadata) in pages.iter().enumerate() {
            if !metadata.evacuation {
                continue;
            }
            let open = metadata
                .kind
                .and_then(|kind| evacuation.open_page(kind, metadata.generation));
            if let Some(open) = open
                && open
                    .and_then(|current| pages.get(current))
                    .is_none_or(|current| metadata.used_bytes < current.used_bytes)
            {
                *open = Some(page);
            }
        }
        evacuation
    }

    fn open_page(&mut self, kind: PageKind, generation: u8) -> Option<&mut Option<usize>> {
        let kind = match kind {
            PageKind::Cons => 0,
            PageKind::HeaderObject => 1,
            PageKind::Large | PageKind::Code | PageKind::Static => return None,
        };
        let generation = usize::from(generation.checked_sub(1)?);
        self.open.get_mut(2 * generation + kind)
    }

    fn page_with_room(
        &mut self,
        state: &mut super::super::State,
        kind: PageKind,
        generation: u8,
        bytes: usize,
    ) -> Option<usize> {
        let open = *self.open_page(kind, generation)?;
        if let Some(page) = open
            && state.pages.get(page).is_some_and(|metadata| {
                metadata
                    .used_bytes
                    .checked_add(bytes)
                    .is_some_and(|end| end <= LOGICAL_PAGE_SIZE)
            })
        {
            return Some(page);
        }
        let free = state
            .pages
            .iter()
            .skip(self.lowest_free)
            .position(PageMetadata::is_free);
        self.lowest_free = free.map_or(state.pages.len(), |offset| self.lowest_free + offset);
        free?;
        let page = self.lowest_free;
        state.retire_page_forwardings(page);
        state.page_range.as_mut()?.take_page(page).ok()?;
        let metadata = state.pages.get_mut(page)?;
        metadata.reset();
        metadata.kind = Some(kind);
        metadata.generation = generation;
        metadata.evacuation = true;
        *self.open_page(kind, generation)? = Some(page);
        Some(page)
    }
}

pub(super) fn allocate_copy(
    state: &mut super::super::State,
    evacuation: &mut EvacuationPages,
    kind: PageKind,
    generation: u8,
    source: *const u64,
    words: usize,
) -> Option<(usize, HeapWords, usize, usize)> {
    let bytes = words.checked_mul(8)?;
    if bytes == 0 || bytes >= LOGICAL_PAGE_SIZE {
        return None;
    }
    let page = evacuation.page_with_room(state, kind, generation, bytes)?;
    let offset = state.pages.get(page)?.used_bytes;
    let range = state.page_range.as_ref()?;
    let page_base = range.page_words_pointer(page)?;
    let word_offset = offset / core::mem::size_of::<u64>();
    // SAFETY: the word offset and copied length fit in this committed evacuation page.
    let destination = unsafe { page_base.as_ptr().add(word_offset) };
    // SAFETY: source is a live object range, destination is a disjoint committed range.
    unsafe { core::ptr::copy_nonoverlapping(source, destination, words) };
    let pointer = NonNull::new(destination)?;
    // SAFETY: destination contains the copied words and the page remains committed in State.
    let managed = unsafe { HeapWords::new(pointer, words) };
    let start = destination.addr();
    state.pages.get_mut(page)?.used_bytes = offset.checked_add(bytes)?;
    Some((start, managed, page, offset))
}

impl super::super::Heap {
    /// How a collection gives its empty groups back to the system.
    ///
    /// The lowest groups with backing stay, up to the volume allocated until the
    /// next collection: allocation takes the lowest free pages, so it would
    /// commit those again at once. Strict forwarding and `set_release_all_groups`
    /// keep none, so a stale pointer into a page the collection emptied faults.
    pub(crate) fn release_surplus_groups(
        &self,
    ) -> impl FnMut(&mut PageRange, usize) -> Result<(), PageError> {
        let mut kept_bytes = if self.strict_forwarding.load(Ordering::Relaxed)
            || self.release_all_groups.load(Ordering::Relaxed)
        {
            0
        } else {
            self.config
                .bytes_considered_between_gcs
                .min(DEFAULT_COLLECTION_INTERVAL)
        };
        move |range, group| {
            if range.is_group_committed(group) == Some(true)
                && let Some(rest) = kept_bytes.checked_sub(range.group_bytes())
            {
                kept_bytes = rest;
                return Ok(());
            }
            range.decommit_group(group)
        }
    }
}

/// Free the pages without live objects and hand every group that became empty to
/// `decommit_group`, lowest first. It may leave the group its backing.
pub(super) fn reclaim_empty_pages(
    state: &mut super::super::State,
    mut decommit_group: impl FnMut(&mut PageRange, usize) -> Result<(), PageError>,
) -> Result<(), PageError> {
    let Some(range) = state.page_range.as_ref() else {
        return Ok(());
    };
    let base = range.base_address();
    let group_count = range.group_count();
    let mut reclaimable = vec![false; state.pages.len()];
    let objects = &state.objects;
    for (metadata, page_reclaimable) in state.pages.iter_mut().zip(&mut reclaimable) {
        let live_extent = metadata
            .extent_owner
            .is_some_and(|owner| objects.get(owner).is_some_and(|object| object.alive));
        let live_start = metadata
            .object_starts
            .iter()
            .any(|(_, index)| objects.get(*index).is_some_and(|object| object.alive));
        if metadata.pinned || live_extent || live_start {
            let original_count = metadata.object_starts.len();
            metadata.object_starts.retain(|(_, index)| {
                objects
                    .get(*index)
                    .is_some_and(|object| object.alive || object.forwarded_to.is_some())
            });
            if metadata.object_starts.len() != original_count {
                metadata.rebuild_object_start_bitmap();
            }
            continue;
        }
        *page_reclaimable = true;
    }

    let mut emptied = vec![false; group_count];
    let mut decommit_error = None;
    for (group, was_emptied) in emptied.iter_mut().enumerate() {
        let Some(pages) = state
            .page_range
            .as_ref()
            .and_then(|range| range.pages_in_group(group))
        else {
            continue;
        };
        let whole_group_reclaimable = reclaimable
            .iter()
            .skip(pages.start)
            .take(pages.len())
            .all(|page_reclaimable| *page_reclaimable);
        if whole_group_reclaimable {
            if let Err(error) = decommit_group(
                state
                    .page_range
                    .as_mut()
                    .ok_or(PageError::PageOutOfBounds)?,
                group,
            ) {
                decommit_error = Some(error);
                break;
            }
            *was_emptied = true;
        }
        for (metadata, is_reclaimable) in state
            .pages
            .iter_mut()
            .zip(&reclaimable)
            .skip(pages.start)
            .take(pages.len())
        {
            if *is_reclaimable {
                metadata.kind = None;
                metadata.generation = 0;
                metadata.pinned = false;
                metadata.used_bytes = 0;
                metadata.owner = None;
                metadata.extent_owner = None;
                metadata.evacuation = false;
                metadata.object_starts.retain(|(_, index)| {
                    state
                        .objects
                        .get(*index)
                        .is_some_and(|object| object.forwarded_to.is_some())
                });
                metadata.rebuild_object_start_bitmap();
                if metadata.object_starts.is_empty() {
                    metadata.incoming_forwarders.clear();
                }
            }
        }
    }
    retire_emptied_objects(state, base, &emptied)?;
    decommit_error.map_or(Ok(()), Err)
}

fn retire_emptied_objects(
    state: &mut super::super::State,
    base: usize,
    emptied: &[bool],
) -> Result<(), PageError> {
    let range = state
        .page_range
        .as_ref()
        .ok_or(PageError::PageOutOfBounds)?;
    for object in &mut state.objects {
        if object.alive || object.words.is_empty() {
            continue;
        }
        let Some(page) = object
            .start
            .checked_sub(base)
            .map(|offset| offset / LOGICAL_PAGE_SIZE)
        else {
            continue;
        };
        if range
            .group_for_page(page)
            .and_then(|group| emptied.get(group))
            .copied()
            .unwrap_or(false)
        {
            object.words.retire();
        }
    }
    Ok(())
}
