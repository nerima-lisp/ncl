# Native debug and unwind information

FR-M09 requires named Lisp frames in Linux `perf record -g` call chains and
`lldb bt`. This contract covers ahead-of-time (AOT) executables and native
code published by the runtime, including JIT compilation and native FASL
loading. The [native backend](native-backend.md) owns frame layout. The
[code-space contract](code-space.md) owns publication and reclamation.

The IR has source identities in `packages/ir/src/types.rs`, but both
backends currently return empty debug-location vectors in
`packages/codegen/src/target_x86_64.rs` and
`packages/codegen/src/target_aarch64.rs`.
`packages/runtime/src/evaluator.rs` publishes function names and
safepoint maps while leaving source locations and debug tables empty.
The executable writers in `packages/objfile/src/executable.rs` emit
minimal ELF and Mach-O images.

Qualify AOT executables, CLI-hosted JIT, and native FASL code on FR-D04's
four release targets. Run perf and LLDB on Linux x86-64 and AArch64, and
LLDB on macOS x86-64 and arm64. The current `flake.nix` package matrix
lacks macOS x86-64. Qualification requires the release artifact and the
applicable tool results for each target.

The FR-M09 implementation owner supplies DWARF, CFI, JIT registration,
and release smoke fixtures. L3-13 owns native FASL serialization and
reader compatibility. FR-M09 supplies and validates the debug records
and the FASL fixture. O-4 consumes this metadata for profiling modes,
counters, and coverage. O-1 supplies [libncl artifacts and its C host](libncl.md#handoff)
on the same targets.

## Decisions

### Function and source identity

Use the IR file and form IDs through lowering. Intern source file names as
normalized, relative UTF-8 paths. Map local source roots before emitting
artifacts, and supply a debugger source map when the checkout differs from
the build layout. Interactive forms use a synthetic source identity.
Compiler-generated instructions with no source retain a function and PC
offset. They carry no fabricated line.

Each code object carries its package-qualified Lisp display name and a
unique linkage identity. Derive names for local functions and lambdas from
their enclosing definition and lexical identity. Runtime redefinitions and
different tiers have distinct code identities, even when their display
names match. Archive AOT debug files against the image identity and JIT
records against the process, code ID, and load address. Use the display name
in the external function symbols or preserve a linkage spelling that the
consumer renders as that name.

Resolve the current PC or saved caller return PC through the leased
[code-space range index](code-space.md#code-retirement-and-the-heap-collector).
Each physical activation selects its own immutable code ID, including
when several tiers of one function are live. Use the target's PC
convention to identify the range. Use the precise safepoint continuation
key for GC maps and the exact transfer site for deoptimization, as
specified by [tiering](tiering.md#garbage-collection-and-fork). The debug
consumer uses the appropriate instruction location within that same code ID.

Build source maps after final layout and branch relaxation. Use code-relative
half-open ranges with endpoints on instruction boundaries. Record the
source span, function, and inline ancestry where known. Keep physical
function ranges, line ranges, safepoint PCs, and unwind rows in their own
tables. Preserve the origins of surviving operations under
[M025](egraph.md#eligible-regions-and-extraction).

Follow the [FASL debug records](fasl.md#debug-and-top-level-records) for
portable source records. The independent `debug-info` feature version 1
adds relocatable CFI and inline ancestry. L3-13 owns format versioning,
feature fingerprints, and reader policy under the
[FASL compatibility contract](fasl.md#compiler-image-and-cache-compatibility).
Validate debug records and bind them to relocated code before publication.
An accepted older FASL retains its original source records. Its absent
extended data cannot qualify the unwind gate. Loading requires no
source compilation.

### Call frame information

Generate DWARF call frame information (CFI) from the same emission steps
that change the stack, save registers, and return control. A common
information entry describes the target ABI's starting rules. A frame
description entry covers a contiguous executable range. Its rows specify
how to recover the canonical frame address, return PC, and preserved
registers at each instruction boundary that changes the rule. The
canonical frame address identifies the caller's stack frame independently
of the current stack pointer.

At x86-64 System V entry, the canonical frame address is RSP plus eight
and the pushed return PC is at that address minus eight. At AArch64 entry
it is SP and the return PC is in X30. Track the RBP or X29/X30 save record,
stack adjustments, callee-saved spills, and each restore.
For both, emit rules across prologues, slow paths, all epilogues, and tail
transfers. Derive rules from instructions, including where a rule takes
effect after a save or restore. Each alternate entry or out-of-line
fragment has independently valid initial rules. A lookup distinguishes an
interrupted instruction PC from a recovered caller return PC at the end
of a call. Apply the recovered-PC bias in the consumer's lookup and keep
the emitted source and unwind ranges at their true instruction addresses.

Emit rules for managed/native call and callback bridges that change SP,
the frame pointer, or a preserved register. The inline assembly in
`packages/sys/src/invoke.rs` already changes SP in both entry paths.
Use a bridge with explicitly annotated instructions if compiler-generated
unwind tables cannot describe those changes. A stack-switch bridge
records enough state to restore the previous SP and CFA. A stopped
debugger with access to both stacks must recover that state. In DWARF
mode, perf samples a contiguous range of stack bytes starting at the
sampled SP. The libdw backend can also read bytes from mapped image files
(DSOs). The stack walk needs the bytes for each required read. It stops
at a read that the sample and the active backend's other memory sources
cannot supply.
[perf libdw memory reads](https://github.com/torvalds/linux/blob/master/tools/perf/util/unwind-libdw.c)

Retain walkable frame-pointer links in generated code and in the NCL
release runtime on the supported Linux profiling path. Plain
`perf record -g` ordinarily uses frame pointers for user stacks on these
targets. In `--call-graph dwarf` mode, perf records user registers and
stack bytes and uses CFI to walk them. Symbols resolve PCs to names after
the walk. Both modes depend on native frames on the observed path meeting
the selected method's requirements. Request native unwind tables where the
release compiler would otherwise omit them. [perf record manual](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/perf-record.txt)

CFI describes inspection of a stopped or sampled stack. Lisp non-local
exits use the [calling convention](calling-convention.md) and
[condition protocol](conditions.md). Platform unwind records carry no
Lisp exception personality or landing pads. Rust panics and foreign
exceptions cannot cross the `extern "C"` interface (FR-RS12).

### AOT artifacts

Use DWARF v5 for source data. Retain the target's platform unwind encoding
for stack walking in the linked image.

| Target | Linked image | Debug data |
| --- | --- | --- |
| Linux ELF, x86-64 and AArch64 | Function symbols with the final text ranges, mapped `.eh_frame`, and `.eh_frame_hdr` discoverable through `PT_GNU_EH_FRAME`. Retain allocated unwind sections after stripping. | Emit DWARF compile units, subprograms, and line tables in `.debug_info`, `.debug_abbrev`, and `.debug_line`, with the supporting sections their entries reference. A separate release debug file uses the same ELF build ID. |
| macOS Mach-O, x86-64 and arm64 | Function symbols and `__TEXT,__eh_frame` with the linked `__TEXT,__unwind_info` pointing to the corresponding FDE for the DWARF fallback encoding. Retain loaded unwind sections in the signed executable. | Emit source DWARF in `__DWARF` sections or a release `.dSYM` whose UUID matches the executable's `LC_UUID`. |

Generate address references using the target's relocations and the final
link or load layout. An image and its sidecar must agree on all function
ranges and the build ID or UUID. Package the debug companion before
stripping, then verify that the final signed or distributed binary still
matches it. [DWARF v5](https://dwarfstd.org/dwarf5std.html),
[ELF separate debug files](https://sourceware.org/gdb/current/onlinedocs/gdb.html/Separate-Debug-Files.html),
[Darwin unwind encodings](https://github.com/apple-oss-distributions/libunwind/blob/main/libunwind/include/mach-o/compact_unwind_encoding.h),
[Apple dSYM identity](https://developer.apple.com/documentation/xcode/building-your-app-to-include-debugging-information).

### JIT registration and retirement

Stage a source map, CFI, and debugger symbol object with each code range.
Resolve the actual loaded text addresses after relocation. Seal and
synchronize caches, then install process unwind records through `ncl-sys`
where supported. Complete all fallible preparation for the entire batch,
including any perf appends, before making the debugger list visible. Pin
process unwind records until their readers quiesce.

Commit prepared debug objects and callable entries in one publication
transaction. Link complete, immutable debugger records before
release-publishing the corresponding function cells. A late attach can
see the previous list or complete new entries, including a sealed entry
in the interval before its function cell is published. Every callable
entry has its debug metadata from the first invocation. A failed
preparation removes staged process-unwind registrations and leaves the
prior debugger list and callable entries intact.

Expose the GDB JIT descriptor and register hook symbols in the release
artifact so LLDB can discover them after linking, LTO, and stripping.
Register a symbol object in the target's format containing named text
ranges, source DWARF, and CFI. Keep its loaded addresses and descriptor
storage stable. Serialize list changes and notify the debugger for both
registration and unregistration. A debugger attaching after publication
must be able to enumerate live entries. On macOS use an LLDB build with
the GDB JIT loader and set `plugin.jit-loader.gdb.enable on` before launch
or attach. [GDB JIT interface](https://sourceware.org/gdb/current/onlinedocs/gdb.html/JIT-Interface.html),
[LLDB loader implementation](https://github.com/llvm/llvm-project/blob/main/lldb/source/Plugins/JITLoader/GDB/JITLoaderGDB.cpp),
[LLDB loader setting](https://github.com/llvm/llvm-project/blob/main/lldb/source/Plugins/JITLoader/GDB/JITLoaderGDBProperties.td).

In the shared `libncl` and the statically linked C host, keep
`__jit_debug_descriptor` and `__jit_debug_register_code` discoverable
through private debugger symbols or a matching symbol companion. Preserve
their addresses and visibility to LLDB after LTO and release stripping.
Document how to load the companion if required. Embedded qualification
uses a process without a competing GDB JIT provider and keeps
`ncl_get_api` as the sole public C ABI export.

For Linux perf, expose an opt-in jitdump stream with the discovery
mapping and a clock shared with the recording. Emit code-load records
with display names, executable bytes, loaded ranges, and unique code
indices. Emit line and unwind records associated with the load according
to jitdump ordering. Jitdump function names and source file names are
NUL-terminated ASCII. In those fields, percent-encode each non-ASCII
UTF-8 byte, literal percent byte, and embedded NUL byte as `%HH` using
uppercase hex. The original names and paths remain in DWARF and source
maps. Use `perf inject --jit` to reconstruct the ELF images and mappings
used during symbolication. Keep the jitdump and generated files available
for offline analysis after exit.
[perf jitdump specification](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/jitdump-specification.txt),
[perf inject manual](https://github.com/torvalds/linux/blob/master/tools/perf/Documentation/perf-inject.txt).

Follow the [retire epoch and leases](code-space.md#code-retirement-and-the-heap-collector).
Retained functions, closures, active PCs, and saved return PCs keep their
old registrations across redefinition. When the range becomes
unreachable and code readers quiesce, unregister its debugger object and
platform CFI before freeing their backing storage. Wait for the relevant
reader leases before address reuse, including readers of the
unregistration notification. Keep recorded code addresses reserved during
a perf capture. Its offline records outlive the executable mappings.
Failed preparation leaves no callable body or live debugger registration.
An append-only perf load record can survive failure of a later record in
the same batch. Keep its address reserved until the capture closes so the
record cannot identify unrelated code.

A Linux jitdump belongs to its opening PID. After a Lisp-continuing fork,
the parent keeps its capture. During [child reset](gc-concurrent.md#fork-handshake)
the child drops the inherited jitdump mapping and descriptor without
flushing buffers or writing a close record. Retain inherited immutable
debugger objects in the child's registry and restore their unwind and
debugger registrations before admission reopens. Record new debugger
events with the child PID and code ID. The first release reports JIT
profiling as unsupported in a continuing child. An exec-only child
performs only the prepared native actions from the fork contract.

### Optimized frames

Name every physical Lisp frame whose PC has a live code range. Record
inlined callees and their call sites in DWARF ranges when the optimization
provides that provenance. A tail transfer reuses or removes a physical frame
according to the [calling convention](calling-convention.md). The minimum
external backtrace omits eliminated tail callers and reports the actual
callee. Preserve names and line identities across separately compiled tiers.
Full optimized-variable recovery remains outside FR-M09.

## Rejected alternatives

- A Lisp-only walk over safepoint maps misses asynchronous PCs and native
  frames, and external unwinders cannot read its root format.
- A perf address-to-name map alone supplies symbols but no line data or
  CFI and cannot establish the validity of the caller chain.
- Copying the final stack layout into every unwind row leaves the saved
  register locations wrong during setup, teardown, or stack switches.
- Forcing source-level frames to survive every optimization would disable
  normal tail transfer and inlining. The test fixture preserves the few
  calls required to demonstrate physical backtraces.

## Open questions

- Freeze the `debug-info` record layout with L3-13. Use the FASL reader
  policy to preserve validation of existing source records.
- Pin tested perf and LLDB versions and confirm process-unwinder
  registration on each native platform, including the AArch64 Linux perf
  DWARF path and the macOS JIT loader. Record any system debugger without
  the required plugin as outside the supported tool configuration.
- Measure the release cost of frame-pointer retention, unwind sections,
  and registration. Bound memory use during an opt-in perf capture before
  enabling it for long-running workloads.

## Handoff

1. Build the fixture twice with source roots remapped to the same relative
   paths. Compare source, range, and CFI records. Validate section layout
   and DWARF with `readelf` or `otool` and `llvm-dwarfdump --verify` as
   appropriate. Inspect CFI at instruction boundaries before and after
   stack adjustments, the ordinary epilogue, a second exit, and a native
   bridge. Require matching build IDs or Mach-O UUIDs and reject attachment
   of a deliberately mismatched debug companion through the normal identity
   lookup.
2. Use the distributed release configuration, including its stripping
   and signing steps, to run the same fixture as native AOT and as
   runtime-generated code. Repeat the runtime test using a native FASL
   with version 1 `debug-info` and no source available to its loader.
   Exercise an older FASL against the documented reader policy and
   confirm the older format cannot satisfy the FR-M09 unwind gate.
   Both call chains run from `NCL-DEBUG-FIXTURE:OUTER` through
   `NCL-DEBUG-FIXTURE:INNER` to the hot `NCL-DEBUG-FIXTURE:LEAF`.
   The single-segment fixture inserts `ncl_debug_probe_bridge`, a trusted
   native C-ABI assembly shim on the Lisp control stack. The shim holds
   no Lisp values, calls the leaf through the native backend's mapped
   entry convention, and provides frame links and CFI. It calls no host
   C or Rust code. The disjoint-stack fixture instead calls the actual
   foreign `ncl_debug_probe_callback` under the
   [runtime stack protocol](signals.md#runtime-mapped-stacks).
   Its leaf calls `ncl_debug_probe_stop` as the LLDB breakpoint. Preserve
   the physical frames and leave address randomization enabled. Record
   artifact identity, tool versions, source maps, and commands.
3. On both Linux architectures, test the AOT, JIT, and native FASL
   variants above. Record each with
   `perf record -g --clockid CLOCK_MONOTONIC -o fixture.data -- <fixture command>`
   and repeat with `--call-graph dwarf`. For JIT and native FASL captures, run
   `perf inject --jit -i fixture.data -o fixture.jit.data`.
   On the AOT data and both injected captures, `perf script -i <data>`
   must contain at least one sample in the hot leaf with the expected
   caller chain in order across the single-segment native shim. Match the sampled PCs
   to the expected loaded ranges and, for JIT code, the recorded code IDs.
   A flat count for the leaf fails the check. Record the event selection,
   configured stack dump size, and sample count for the accepted chain.
   Keep the required chain within the single captured stack segment. For
   the disjoint-stack fixture, record the DWARF backend, actual sampled
   byte bounds, and the address and size of a required read on the older
   stack. Show that this read falls outside the sample and that the
   backend cannot obtain the bytes from a DSO or another memory source.
   Require the walk to reach the last recoverable frame and report no
   frames that depend on the unavailable bytes. Use a JIT fixture with
   a non-ASCII Lisp name and source path. Check the ASCII fields in the
   jitdump and the expected escaped spellings after `perf inject --jit`.
4. On each native release target, launch the AOT, JIT, and native FASL
   fixtures under LLDB. In each case set a breakpoint at the native stop
   function, run, and issue `bt`.
   Assert the Lisp names, source lines, foreign callback, and ordering.
   Stop on the new stack and check that LLDB recovers the independently
   saved older SP and CFA and the expected
   older Lisp and C frames. Exercise late JIT attach, then hold a
   saved closure across redefinition and check both definitions resolve
   to their own code IDs and source ranges. Retire the old range and
   verify its object is no longer registered before address reuse.
   On Linux, inject a failure after a perf append. Confirm that no callable
   body or debugger entry appears and the failed batch's recorded addresses
   stay reserved for that capture.
5. Run an optimized fixture with one inline site and one tail transfer.
   Check that emitted inline source ranges name the expected callee at the
   expected call site and that an eliminated tail frame is absent from
   the physical call chain. Exercise a recoverable Lisp non-local exit and
   callback error across a native bridge, and require normal return or
   status propagation through `extern "C"` frames.
6. Keep tier-0 and tier-1 activations of one function simultaneously live
   while changing its dispatch entry. Use the
   [mixed-tier fixture](tiering.md#implementation-handoff) to verify each
   frame's GC roots during movement, its deoptimization record, and its
   names, source and unwind data in LLDB. Correlate Linux perf PCs with
   the same code IDs on the single-segment fixture.
7. Fork with parent JIT capture active. In the continuing child inspect
   inherited code with LLDB, publish and retire another code range, and
   require the documented unsupported result for JIT profiling. Match
   both PIDs and the inherited code IDs in the trace. Verify the parent's
   jitdump has no child writes, including close records, and resolves
   later parent loads.
