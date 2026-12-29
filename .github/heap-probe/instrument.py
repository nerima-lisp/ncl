from pathlib import Path
import sys

root = Path(sys.argv[1])


def insert(path, anchor, addition):
    file = root / path
    source = file.read_text()
    if source.count(anchor) != 1:
        raise SystemExit(f"expected one anchor in {path}: {anchor}")
    file.write_text(source.replace(anchor, anchor + addition, 1))


insert("packages/sys/src/lib.rs", '//! The single unsafe boundary of the NCL runtime.\n', '''
pub mod diag {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTS: [AtomicU64; 20] = [const { AtomicU64::new(0) }; 20];
    pub fn hit(index: usize) {
        let count = COUNTS[index].fetch_add(1, Ordering::Relaxed) + 1;
        if matches!(index, 0 | 2 | 4) && count % 1_000_000 == 500_000 {
            eprintln!("DIAG_SAMPLE {index} {count}\\n{}", std::backtrace::Backtrace::force_capture());
        }
    }
    pub struct Report;
    impl Drop for Report {
        fn drop(&mut self) {
            for (index, count) in COUNTS.iter().enumerate() {
                eprintln!("DIAG_COUNT {index} {}", count.load(Ordering::Relaxed));
            }
        }
    }
}
''')
insert("src/main.rs", "fn main() -> std::process::ExitCode {\n", "    let _diag_report = ncl_sys::diag::Report;\n")
sites = [
    ("packages/sys/src/heap/roots.rs", "    fn register_root(&self, value: *mut Word) -> RootToken {\n", 0, "crate"),
    ("packages/sys/src/heap/roots.rs", "    pub fn unregister_root(&self, token: RootToken) -> Result<(), HeapRootError> {\n", 1, "crate"),
    ("packages/sys/src/heap.rs", "    pub(crate) fn read_word(&self, object: Word, slot: usize) -> Option<Word> {\n", 2, "crate"),
    ("packages/sys/src/heap.rs", "    pub(crate) fn widetag(&self, object: Word) -> Option<u8> {\n", 3, "crate"),
    ("packages/sys/src/heap/lookup.rs", "    pub(super) fn find_raw(state: &State, value: Word) -> Option<usize> {\n", 4, "crate"),
    ("packages/object/src/roots.rs", "pub fn push_heap_root(runtime: &Runtime, value: &mut Word) -> RootToken {\n", 5, "ncl_sys"),
    ("packages/object/src/roots.rs", "    pub fn new(ctx: &ThreadContext, value: Word) -> Result<Self, ObjectError> {\n", 6, "ncl_sys"),
    ("packages/object/src/object_access.rs", "pub fn get(ctx: &ThreadContext, object: Word, tag: u8, slot: usize) -> Result<Word, ObjectError> {\n", 7, "ncl_sys"),
    ("packages/lib/numbers/src/random.rs", "fn next_word(ctx: &mut ThreadContext, state: Word) -> Result<u64, ObjectError> {\n", 8, "ncl_sys"),
    ("packages/sys/src/heap/lookup.rs", "    pub(super) fn find_for_mutator(&self, state: &mut State, value: Word) -> Option<usize> {\n", 9, "crate"),
    ("packages/sys/src/heap/lookup.rs", "    pub(super) fn find(state: &State, value: Word) -> Option<usize> {\n", 10, "crate"),
    ("packages/sys/src/heap/roots.rs", "    pub fn push_root_cell(&self, value: &Cell<Word>) -> RootToken {\n", 11, "crate"),
]
for path, anchor, index, namespace in sites:
    insert(path, anchor, f"    {namespace}::diag::hit({index});\n")

insert("packages/clos/Cargo.toml", "[dependencies]\n", 'ncl-sys = { path = "../sys" }\n')
insert("packages/clos/src/lib_dispatch_lookup.rs", "    while plist.is_cons() {\n", "        ncl_sys::diag::hit(12);\n")
insert("packages/clos/src/lib_dispatch_lookup.rs", "        if let Some(cache) = DispatchCache::read(ctx, value)? {\n", "            ncl_sys::diag::hit(13);\n")
insert("packages/clos/src/lib_dispatch_lookup.rs", "    while plist != Word::NIL {\n", "        ncl_sys::diag::hit(14);\n")
insert("packages/clos/src/lib_dispatch_lookup.rs", "    if plist == cache.plist {\n", "        ncl_sys::diag::hit(15);\n")
insert("packages/object/src/primitives.rs", "pub fn car(ctx: &ThreadContext, word: Word) -> Result<Word, ObjectError> {\n", "    ncl_sys::diag::hit(16);\n")
insert("packages/object/src/primitives.rs", "pub fn cdr(ctx: &ThreadContext, word: Word) -> Result<Word, ObjectError> {\n", "    ncl_sys::diag::hit(17);\n")
insert("packages/sys/src/heap/lookup.rs", "            Self::find_raw(state, value)\n", "                .inspect(|_| crate::diag::hit(18))\n")
insert("packages/sys/src/heap/lookup.rs", "            if let Some(next) = object.forwarded_to {\n", "                crate::diag::hit(19);\n")
