#!/usr/bin/env python3
"""Instrument temporary checkouts for differential benchmark counters."""
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
candidate = sys.argv[2] == "candidate"


def replace(path, old, new, expected=1):
    p = root / path
    text = p.read_text()
    count = text.count(old)
    if count != expected:
        raise RuntimeError(f"{path}: expected {expected} occurrences, found {count}: {old!r}")
    p.write_text(text.replace(old, new))


def entry(path, name, index):
    p = root / path
    text = p.read_text()
    pattern = rf"(?s)(\b(?:pub(?:\([^)]*\))?\s+)?fn\s+{re.escape(name)}(?:<[^{{;]*?>)?\s*\([^{{;]*?\)\s*(?:->\s*[^{{;]*?)?\s*\{{)"
    changed, count = re.subn(pattern, rf"\1\n    ncl_sys::gf_diagnostics::add({index}, 1);", text, count=1)
    if count != 1:
        raise RuntimeError(f"{path}: cannot locate function {name}")
    p.write_text(changed)


replace("packages/sys/src/lib.rs", "mod allocation_tracking;", """pub mod gf_diagnostics {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub static COUNTS: [AtomicU64; 19] = [const { AtomicU64::new(0) }; 19];
    pub fn add(index: usize, amount: u64) { COUNTS[index].fetch_add(amount, Ordering::Relaxed); }
    pub fn snapshot() -> Vec<u64> { COUNTS.iter().map(|n| n.load(Ordering::Relaxed)).collect() }
}
mod allocation_tracking;""")
replace("packages/clos/Cargo.toml", "[dependencies]\n", "[dependencies]\nncl-sys = { path = \"../sys\" }\n")
replace("src/main.rs", "fn main() -> std::process::ExitCode {", """struct GfDiagnostics;
impl Drop for GfDiagnostics {
    fn drop(&mut self) { eprintln!("GF_DIAG {:?}", ncl_sys::gf_diagnostics::snapshot()); }
}
fn main() -> std::process::ExitCode {
    let _gf_diagnostics = GfDiagnostics;""")
entry("packages/clos/src/lib_dispatch.rs", "clos_dispatch_builtin", 0)
entry("packages/clos/src/lib_dispatch.rs", "dispatch_uncached", 6)
if candidate:
    entry("packages/clos/src/lib_dispatch.rs", "dispatch_cached_initialization", 1)
    entry("packages/clos/src/lib_dispatch.rs", "dispatch_uncached_initialization", 7)
    entry("packages/clos/src/lib_dispatch_terminal.rs", "lookup_class_designator", 11)
entry("packages/clos/src/initialization.rs", "make_instance_builtin", 12)
entry("packages/object/src/runtime.rs", "builtin_symbol", 8)
entry("packages/object/src/runtime.rs", "function", 9)
entry("packages/object/src/registry_extensions.rs", "class", 13)
entry("packages/object/src/package.rs", "intern", 10)

p = root / "packages/clos/src/lib_dispatch_lookup.rs"
text = p.read_text()
start = text.index("fn cached_call(")
end = text.index("/// What stands for the class", start)
part = text[start:end]
part, count = re.subn(r"(\) -> Result<CacheLookup, ObjectError> \{)", r"\1\n    ncl_sys::gf_diagnostics::add(2, 1);", part, count=1)
if count != 1:
    raise RuntimeError("cached_call signature not found")
if part.count("return Ok(CacheLookup::Missing);") != 4:
    raise RuntimeError("unexpected cached_call missing branches")
part = part.replace("return Ok(CacheLookup::Missing);", "ncl_sys::gf_diagnostics::add(4, 1); return Ok(CacheLookup::Missing);")
part = part.replace("return Ok(CacheLookup::NeedsClasses(cache.positions));", "ncl_sys::gf_diagnostics::add(5, 1); return Ok(CacheLookup::NeedsClasses(cache.positions));")
part = part.replace("    Ok(CacheLookup::Found(if is_core", "    ncl_sys::gf_diagnostics::add(3, 1);\n    Ok(CacheLookup::Found(if is_core")
p.write_text(text[:start] + part + text[end:])
replace("packages/sys/src/heap/allocation.rs", "        let bytes = self.validate_allocation(thread, words)?;", "        let bytes = self.validate_allocation(thread, words)?;\n        crate::gf_diagnostics::add(14, 1);\n        crate::gf_diagnostics::add(15, bytes as u64);")
replace("packages/sys/src/heap/collect.rs", "        let mut state = self.lock_state();\n        self.flush_pending_allocations(&mut state);", "        crate::gf_diagnostics::add(16, 1);\n        let mut state = self.lock_state();\n        self.flush_pending_allocations(&mut state);")
replace("packages/sys/src/heap_state/allocations.rs", "            let bytes = words\n                .checked_mul(word_size)\n                .ok_or(PageError::AddressSpaceOverflow)?;", "            let bytes = words\n                .checked_mul(word_size)\n                .ok_or(PageError::AddressSpaceOverflow)?;\n            crate::gf_diagnostics::add(17, 1);\n            crate::gf_diagnostics::add(18, bytes as u64);")
