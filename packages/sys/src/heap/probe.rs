//! Measurement-only switches (never lands).
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

fn flag(cell: &'static OnceLock<String>, name: &str) -> &'static str {
    cell.get_or_init(|| std::env::var(name).unwrap_or_default())
}
/// `main`: 4 MiB per thread only. `fixed16`: 16 MiB per thread only.
/// `bytes`: budget without page counts. Empty: the candidate.
pub(super) fn pacing() -> &'static str {
    static CELL: OnceLock<String> = OnceLock::new();
    flag(&CELL, "PROBE_PACING")
}
pub(super) fn refill() -> bool {
    static CELL: OnceLock<String> = OnceLock::new();
    flag(&CELL, "PROBE_REFILL") == "1"
}
pub(super) fn escalate() -> bool {
    static CELL: OnceLock<String> = OnceLock::new();
    flag(&CELL, "PROBE_ESCALATE") == "1"
}
fn trace_every() -> usize {
    static CELL: OnceLock<String> = OnceLock::new();
    flag(&CELL, "PROBE_TRACE").parse().unwrap_or(0)
}
/// Large-object pages taken since the last collection.
pub(super) static LARGE_PAGES: AtomicUsize = AtomicUsize::new(0);
static FULL: AtomicUsize = AtomicUsize::new(0);

pub(super) fn trace(state: &super::State, full: bool, last_words: bool) {
    let every = trace_every();
    if every == 0 {
        return;
    }
    let fulls = FULL.fetch_add(usize::from(full), Ordering::Relaxed) + usize::from(full);
    if !last_words && !(state.gc_epoch as usize).is_multiple_of(every) {
        return;
    }
    let mut free = 0;
    let mut large = 0;
    let mut cons = [0_usize; 3];
    let mut old_used = 0;
    let mut old_live = 0;
    let mut sparse = 0;
    for page in &state.pages {
        if page.is_free() {
            free += 1;
        } else if page.kind == Some(crate::PageKind::Large) {
            large += 1;
        } else if page.kind == Some(crate::PageKind::Cons) {
            cons[usize::from(page.generation.min(2))] += 1;
            if page.generation >= 2 {
                let live = page
                    .object_starts
                    .iter()
                    .filter(|(_, index)| state.objects.get(*index).is_some_and(|o| o.alive))
                    .count()
                    * 16;
                old_used += page.used_bytes;
                old_live += live;
                sparse += usize::from(live * 10 < super::LOGICAL_PAGE_SIZE);
            }
        }
    }
    eprintln!(
        "GC epoch={} full={} fulls={fulls} free={free} large={large} cons0={} cons1={} cons2={} cons2_used={old_used} cons2_live={old_live} cons2_under10pct={sparse}{}",
        state.gc_epoch, u8::from(full), cons[0], cons[1], cons[2],
        if last_words { " LAST" } else { "" }
    );
}
