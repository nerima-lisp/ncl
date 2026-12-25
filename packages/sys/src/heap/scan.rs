use super::{PageKind, State, WIDETAG_MASK};
use crate::ReferenceLayout;
use crate::heap_state::Object;
use std::iter::{Chain, Copied};
use std::ops::Range;

const CONS_WORDS: &[usize] = &[0, 1];
const WIDETAGS: usize = 1 << u8::BITS;

/// The words of one object that hold references, each once.
type ReferenceWords<'a> = Chain<Copied<std::slice::Iter<'a, usize>>, Range<usize>>;

/// The registered reference layouts as one collection reads them.
pub(super) struct Layouts {
    by_widetag: Vec<ReferenceLayout>,
}

impl Layouts {
    pub(super) fn of(state: &State) -> Self {
        let mut by_widetag = vec![
            ReferenceLayout {
                reference_words: Vec::new(),
                boxed_from: None,
            };
            WIDETAGS
        ];
        for (widetag, layout) in &state.layouts {
            let Some(entry) = by_widetag.get_mut(usize::from(*widetag)) else {
                continue;
            };
            entry.clone_from(layout);
            let boxed_from = layout.boxed_from;
            entry
                .reference_words
                .retain(|word| boxed_from.is_none_or(|start| *word < start));
            entry.reference_words.sort_unstable();
            entry.reference_words.dedup();
        }
        Self { by_widetag }
    }

    pub(super) fn reference_words(&self, object: &Object) -> ReferenceWords<'_> {
        if object.kind == PageKind::Cons {
            return CONS_WORDS.iter().copied().chain(0..0);
        }
        let header = object.words.first().copied().unwrap_or(0);
        let layout = usize::try_from(header & WIDETAG_MASK)
            .ok()
            .and_then(|widetag| self.by_widetag.get(widetag));
        let fixed = layout
            .map(|layout| layout.reference_words.as_slice())
            .unwrap_or_default();
        let boxed = layout
            .and_then(|layout| layout.boxed_from)
            .map_or(0..0, |start| start..object.words.len());
        fixed.iter().copied().chain(boxed)
    }
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
