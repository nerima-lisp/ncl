use super::super::{HeapWords, PageKind};
use crate::heap::{LOGICAL_PAGE_SIZE, PageError, PageRange};
use core::ptr::NonNull;
pub(super) fn allocate_copy(
    state: &mut super::super::State,
    kind: PageKind,
    generation: u8,
    source: *const u64,
    words: usize,
) -> Option<(usize, HeapWords, usize, usize)> {
    let bytes = words.checked_mul(8)?;
    if bytes == 0 || bytes >= LOGICAL_PAGE_SIZE {
        return None;
    }
    let page = state.pages.iter().position(|metadata| {
        metadata.evacuation
            && metadata.kind == Some(kind)
            && metadata.generation == generation
            && metadata
                .used_bytes
                .checked_add(bytes)
                .is_some_and(|end| end <= LOGICAL_PAGE_SIZE)
    });
    let page = if let Some(page) = page {
        page
    } else {
        let page = state.pages.iter().position(|metadata| {
            metadata.kind.is_none()
                && metadata.owner.is_none()
                && metadata.extent_owner.is_none()
                && !metadata.pinned
        })?;
        state.retire_page_forwardings(page);
        let range = state.page_range.as_mut()?;
        range.commit_page(page).ok()?;
        range.clear_page(page).ok()?;
        let metadata = state.pages.get_mut(page)?;
        metadata.reset();
        metadata.kind = Some(kind);
        metadata.generation = generation;
        metadata.evacuation = true;
        page
    };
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

    let mut decommitted = vec![false; group_count];
    let mut decommit_error = None;
    for (group, was_decommitted) in decommitted.iter_mut().enumerate() {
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
            *was_decommitted = true;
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
    retire_decommitted_objects(state, base, &decommitted)?;
    decommit_error.map_or(Ok(()), Err)
}

fn retire_decommitted_objects(
    state: &mut super::super::State,
    base: usize,
    decommitted: &[bool],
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
            .and_then(|group| decommitted.get(group))
            .copied()
            .unwrap_or(false)
        {
            object.words.retire();
        }
    }
    Ok(())
}
