use super::{CodePtr, CodeRegistry};
use crate::Word;
use std::collections::BTreeMap;

/// Code handed over since the last full collection that makes another one due.
const FRESH_CODE_BUDGET: usize = 64 * 1024 * 1024;

/// Published code whose lifetime follows a heap `CODE` object.
#[derive(Debug, Default)]
pub struct ManagedCode {
    // check-added-lines: allow(word-table) weak table: the collector reads and relocates each owner
    entries: BTreeMap<usize, (CodePtr, Word)>,
    retired: Vec<CodePtr>,
    /// Page bytes handed over since the last full collection.
    fresh: usize,
}

impl ManagedCode {
    pub fn insert(&mut self, code: CodePtr, owner: Word) {
        self.fresh += super::page_bytes(code.len());
        self.entries.insert(code.address(), (code, owner));
    }

    pub fn owner(&self, pc: usize) -> Option<Word> {
        let (base, (code, owner)) = self.entries.range(..=pc).next_back()?;
        (pc - base < code.len()).then_some(*owner)
    }

    /// Owners of the ranges that `word` can execute in or return to.
    pub fn owners_of_pc(&self, word: u64) -> impl Iterator<Item = Word> + '_ {
        let pc = usize::try_from(word).unwrap_or(0);
        let covered = self
            .entries
            .first_key_value()
            .zip(self.entries.last_key_value())
            .is_some_and(|((first, _), (last, (code, _)))| {
                pc >= *first && pc <= last.saturating_add(code.len())
            });
        [pc, pc.wrapping_sub(1)]
            .into_iter()
            .filter(move |_| covered)
            .filter_map(|pc| self.owner(pc))
    }

    #[cfg(feature = "test-support")]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn owners_mut(&mut self) -> impl Iterator<Item = &mut Word> {
        self.entries.values_mut().map(|(_, owner)| owner)
    }

    pub fn owners(&self) -> impl Iterator<Item = (usize, Word)> + '_ {
        self.entries
            .iter()
            .map(|(base, (_, owner))| (*base, *owner))
    }

    pub fn retire(&mut self, bases: &[usize], registry: &mut CodeRegistry) {
        for base in bases {
            if let Some((code, _)) = self.entries.remove(base) {
                registry.unregister(&code);
                self.retired.push(code);
            }
        }
    }

    pub fn take_retired(&mut self) -> Vec<CodePtr> {
        std::mem::take(&mut self.retired)
    }

    pub const fn collection_due(&self) -> bool {
        self.fresh > FRESH_CODE_BUDGET
    }

    pub const fn note_full_collection(&mut self) {
        self.fresh = 0;
    }
}
