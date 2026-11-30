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

The debug format and LLDB/JIT contract covers x86-64 and AArch64 on both
native operating systems. Qualify Linux x86-64 and AArch64 with perf and
LLDB, and macOS x86-64 and arm64 with LLDB. The current `flake.nix` package
matrix lacks macOS x86-64, so the implementation lane must cover it before
claiming the four-target FR-D04 release requirement.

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

Build the source map after final instruction layout and branch relaxation.
Use code-relative half-open ranges whose endpoints fall on instruction
boundaries. Each range carries its source span, function identity, and
inline ancestry when available. Keep physical function ranges, line
ranges, GC safepoint PCs, and unwind rows in their respective tables.
Follow the [FASL debug records](fasl.md#debug-and-top-level-records) for
portable source records. M09 and L3-13 use the version 1 `debug-info`
capability for relocatable CFI and inline ancestry. Record it in the FASL
feature metadata and cache fingerprint. Use a new semantic FASL version
for the added records, with an explicit reader policy as defined by the
[FASL compatibility contract](fasl.md#compiler-image-and-cache-compatibility).
Validate all records and bind them to the relocated code before publication.
An old FASL remains subject to its existing compatibility checks. If it
loads, it retains its existing source records and never claims external
CFI or inline ancestry. Loading it does not invoke a source compiler to
recover that information.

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
unwind tables cannot describe those changes. A bridge that switches
between the native stack and a Lisp control stack must describe the saved
caller stack state. A reader without memory from the older stack ends at
the bridge. Confirm the mixed-call fixture on a sampled stack segment that
contains both Lisp and native frames.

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

For Linux perf, expose an opt-in jitdump stream with the discovery
mapping and a clock shared with the recording. Emit code-load records
with display names, executable bytes, loaded ranges, and unique code
indices. Emit line and unwind records associated with the load according
to jitdump ordering. Use `perf inject --jit` to reconstruct the ELF
images and mappings used during symbolication. Keep the jitdump and
generated files available for offline analysis after exit.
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

- Assign the semantic FASL version and wire layout for the version 1
  `debug-info` capability with L3-13. Preserve existing debug fields and
  their validation for readers that support older FASLs.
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
   confirm the older format cannot satisfy the M09 unwind gate. Build a
   call chain from
   `NCL-DEBUG-FIXTURE:OUTER` through `NCL-DEBUG-FIXTURE:INNER` and
   `ncl_debug_probe_callback` to the hot `NCL-DEBUG-FIXTURE:LEAF`. Keep
   those physical calls in the release fixture. Inside the leaf, call
   `ncl_debug_probe_stop` as the LLDB breakpoint. Leave address
   randomization enabled. Record the release artifact identity, tool
   versions, source maps, and commands.
3. On both Linux architectures, record with
   `perf record -g --clockid CLOCK_MONOTONIC -o fixture.data -- <fixture command>`
   and repeat with `--call-graph dwarf`. For JIT captures, run
   `perf inject --jit -i fixture.data -o fixture.jit.data`.
   On the AOT data and the injected JIT data, `perf script -i <data>`
   must contain at least one sample in the hot leaf with the expected
   caller chain in order across the native callback. Match the sampled PCs
   to the expected loaded ranges and, for JIT code, the recorded code IDs.
   A flat count for the leaf fails the check. Record event selection, stack dump size, and the
   sample count for the accepted chain.
4. On each native release target, launch the fixture under LLDB, set a
   breakpoint at the native stop function, run, and issue `bt`.
   Assert the Lisp names, expected source lines, native callback, and
   ordering on the same stack. Exercise late JIT attach, then hold a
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
