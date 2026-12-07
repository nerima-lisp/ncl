# WebAssembly target

This contract defines the first WebAssembly target for FR-M08 and the V16
conformance check. The [compiler pipeline](compiler-pipeline.md) currently
takes low-level IR through a native encoder and publishes native code. The
WebAssembly backend shares Lisp semantics with that pipeline and has its own
code and runtime ABI.

## Decisions

### Code and runtime boundary

Lower verified HIR to verified MIR, then lower MIR to a wasm32 core module
(`.wasm`) for either host profile. Put the Wasm emitter at the codegen
boundary before native machine lowering. Use Wasm locals, structured control
flow, and typed indirect calls for generated functions. Keep the native
entry registers, relocation records, and executable-memory publication in
the [native backend](native-backend.md). Wasm code has its own stable module
imports and exports, closure entry convention, and initialization. Tag core
modules with their host import profile. Reject incompatible targets or ABI
versions before installing definitions.

For compilation within the guest, lower to portable guest bytecode and
execute it in the guest runtime. This path is independent of
[native tiering](tiering.md). `EVAL` runs forms in the guest. `COMPILE`
returns a callable bytecode function. `COMPILE-FILE` serializes the
bytecode with its format version, guest ABI, and required capabilities.
`LOAD` accepts common-profile artifacts on either host. Reject an
unsupported profile, capability, version, incompatible ABI, malformed
artifact, or native FASL before installing definitions or running an
initializer. Both compilation paths obey the guest closure-call ABI
for lexical scope, multiple values, and non-local exits. The host
provides no import for compiling or instantiating generated code.

Keep one guest runtime for both profiles. The selected collector
determines the guest value and reference representation. Preserve
numeric semantics independently of the wasm32 address width. The
1.0 emitter uses scalar instructions without requiring SIMD128.
The guest omits the native [SB-SIMD packages and feature keywords](simd.md).
Keep mutable globals, multiple values, closures, binding records, catch
records, and cleanup records in guest state. A non-local exit propagates
through the guest ABI and runs Lisp cleanups in order. Host calls return
success or typed failure to the guest and cannot unwind across the import
or export boundary.

The host interface moves scalars, opaque handles, and copied byte ranges.
Validate the range against the current linear memory before accessing it.
A host handle retains a registered guest root until release. The host
reacquires any view after a guest call can grow memory. The host never
receives a process address or a Lisp heap reference.

| Profile | Entry and capabilities |
| --- | --- |
| WASI | Build a Preview 1 command module with `_start`. Use argument and environment providers, streams, clocks, and explicitly preopened paths. The conformance runner preopens the pinned suite and a writable per-run sandbox. |
| Browser | Instantiate a core module through the JavaScript WebAssembly API. Export explicit runtime initialization and a source evaluation entry. Supply console streams, a sandboxed virtual file store, and clock imports from the adapter. Ship without WASI imports, shared memory, or native OS calls. |

Runtime adapters translate denied or unavailable capabilities to Lisp
conditions using [the condition contract](conditions.md). An absent extension
signals `SIMPLE-ERROR` with the operation and capability in the format
arguments unless that extension defines a more specific condition. A file
operation uses the applicable file condition. Keep each adapter's imports
enumerable in the artifact so the lane can audit the actual capabilities.
[WebAssembly portability](https://webassembly.org/docs/portability/)
[WebAssembly JavaScript API](https://webassembly.org/getting-started/js-api/)
[Wasmtime command modules](https://docs.wasmtime.dev/cli-options.html#running-webassembly-cli-programs)

### Supported engines

Target WASI Preview 1 on Wasmtime 51.0.0 or later. The desktop browser
floors are Chrome 119, Firefox 120, and Safari 18.2 with their default
WebAssembly features. Both heap candidates must run on these releases,
which support WasmGC. Feature-disabled runs are probe controls. Record
exact builds, OS, architecture, and feature flags for comparison and V16.
[Wasmtime 51.0.0](https://github.com/bytecodealliance/wasmtime/releases/tag/v51.0.0) ·
[Chrome](https://developer.chrome.com/blog/wasmgc/) ·
[Firefox](https://groups.google.com/a/mozilla.org/g/dev-platform/c/PNMmXnB6ba4) ·
[Safari](https://webkit.org/blog/16301/webkit-features-in-safari-18-2/)

### Heap and collection

The guest has one mutator and unshared linear memory for byte buffers.
The Lisp heap can use NCL-managed precise stop-the-world collection in
linear memory or [WasmGC typed references](https://webassembly.org/news/2025-09-17-wasm-3.0/).
Guest lowering keeps live
values rooted across each GC-capable call. The linear-memory candidate
publishes registered root slots and reloads moved references. The
WasmGC candidate must account for globals, rooted handles, weak
references, and finalizers within its engine-managed representation.


Share the [heap contract's](gc-interface.md) reachability, identity, and
storage reuse rules. Guest layout and page accounting are defined here.
Track live and reusable bytes and committed pages where the engine exposes
them. A collection may free guest storage while committed backing stays
the same. Report exhaustion as a catchable Lisp storage condition.
Use branded root handles, verified lowering input, and compile-time
layout checks for shared ABI fields (FR-RS01, FR-RS02, FR-RS06).
Keep unsafe platform adapters in `ncl-sys` under the
[coding standards](coding-standards.md).

### GC comparison before selection

C-2 owns the paired comparison and records the choice before M-8
implements the production heap. Use the same compiler revision,
input data, and Lisp-visible object accounting for both candidates.

- Run the saved list probe and a deterministic cyclic graph with shared
  nodes and a 32 MiB logical live set. Check reachable contents, node
  counts, and EQ identity. Drop the last strong edge and check weak
  clearing and one finalizer call per eligible object at the designated
  collection checkpoints. Use the first observed completed collection
  after each workload phase. Trigger collection through test-only engine
  instrumentation or sustained allocation pressure with collection events.
  Record how checkpoints were observed on each engine. If completion is
  unobservable, record that gap and leave selection open.
- Run a closure and rooted-handle workload that allocates transient
  objects totaling four times the quota. Force collection and check the
  retained values. Grow a live set past the quota and require a catchable
  storage condition followed by successful evaluation in the same runtime.

Use a 64 MiB per-runtime quota in logical Lisp object bytes for both
candidates. Count collector metadata, reserves, and engine overhead in
a separate 256 MiB peak resident memory allowance above the idle host
adapter. Define the object accounting, isolated host process set, and
measurement method before the run. Measure repeated elapsed times, p95
and maximum collection pauses, peak resident bytes, and stripped
release artifact sizes on the supported engine floors. Record the
measurement method for engine collection pauses and flag missing data.

A candidate qualifies only when it passes the semantic and memory checks
on every floor. Select the sole qualifying candidate when there is one.
If both qualify, prefer the lower geometric mean of
paired median elapsed times when it is more than 5% lower. Within 5%,
compare worst-case p95 pause, then worst-case peak resident bytes, then
total stripped artifact bytes, preferring smaller values. If neither
qualifies, required comparisons are unavailable, or the measures tie,
keep selection open and record why. Give M-8 the choice, raw results,
and pinned input and engine manifest when selection closes.

### Allocation and reachability probe

The two WAT modules create a 32-node live list and then make and discard a
128-node list at each of 2,048 checkpoints. They check every node value
and the terminating null in both lists. The linear-memory arm copies the
live list into alternating 2,048-byte semispaces on each checkpoint and
reuses the old space. The WasmGC arm uses typed struct references and the
engine's collector.

This probe measures fixed-buffer reuse and feature-disabled controls.
It ran on macOS arm64 using Wasmtime 51.0.0 and wasm-tools 1.263.0.

| Observation | Linear memory | WasmGC |
| --- | ---: | ---: |
| Node allocation requests | 262,176 | 262,176 |
| Retained-list checksum | 1,081,344 | 1,081,344 |
| Discarded-list checksum | 16,908,288 | 16,908,288 |
| Stripped module size | 686 bytes | 427 bytes |
| Explicit collection checkpoints | 2,048 | Managed by the engine |
| Peak occupied bytes in a guest semispace | 1,280 | Engine heap occupancy unobserved |
| Committed linear memory | 1 page (64 KiB) | Module declares no linear memory |

The linear-memory arm reused its fixed guest buffer. Disabling copying in the
same arm trapped at the allocation limit. Disabling WasmGC rejected the
typed-struct module at validation. The smaller WasmGC module delegates
allocation and tracing to Wasmtime. This probe leaves timing, process
memory, cycles, weak references, and browser behavior unmeasured.

Copy `linear.wat`, `wasmgc.wat`, and `run_probe.py` from
`conformance/wasm/gc-probe/` into an empty scratch directory. The original
Nix input was nixpkgs revision `d9479961b0aad699cf4ab2f6b5b4d8751dabeaea`
(NAR hash `sha256-HunDlGCH5bjca3BHwRWYAEysLtHazGhqteeKXWH04Pk=`).
Run from scratch. `results.json` records each subprocess, its exit
status, and stripped binary sizes and hashes. The command outputs are
under `logs/`.

```sh
nixpkgs_ref=github:NixOS/nixpkgs/d9479961b0aad699cf4ab2f6b5b4d8751dabeaea
nix shell "${nixpkgs_ref}#wasmtime" "${nixpkgs_ref}#wasm-tools" \
  "${nixpkgs_ref}#python3" "${nixpkgs_ref}#coreutils" "${nixpkgs_ref}#which" \
  --command timeout -k 3s 45s python3 run_probe.py > results.json
```

The runner parses and strips both modules, then validates them, including
`wasm-tools validate --features=-gc linear.wasm`. It asserts the outputs
and control diagnostics for these invocations.

```sh
wasmtime run -W gc=n --invoke run linear.wasm 1
wasmtime run -W gc=y --invoke run wasmgc.wasm
wasmtime run -W gc=n --invoke run linear.wasm 0
wasmtime run -W gc=n --invoke run wasmgc.wasm
```

The first two returned exit 0. The no-copy control returned exit 134 and
the feature-disabled WasmGC control returned exit 1. The runner returned
exit 0 after checking all four results.

## Rejected alternatives


- Make the Wasm target a native FASL wrapper. Native artifacts carry
  machine code and platform metadata. Their relocations and frame maps
  cannot describe Wasm indirect calls and guest root slots.
- Give the browser adapter access to host APIs by string or address. An
  explicit import list lets the runtime report unavailable operations and
  keeps the same Lisp behavior across both hosts.

## Platform exclusions

The following capabilities are absent from both first-release profiles.
A Lisp caller receives a documented condition for each unavailable
operation. An available operation with a denied capability follows its
normal error path.

| Capability | Boundary and evidence required for an exclusion |
| --- | --- |
| Threads and synchronization across Lisp threads | The runtime has one mutator and declares unshared memory. An excluded case must actually require another Lisp thread or inter-thread synchronization. |
| Native FFI and dynamic libraries | There are no arbitrary symbol, address, or native library imports. An excluded case must exercise native foreign call or native-library loading behavior. |
| Process creation, including `RUN-PROGRAM` and `FORK` | Both profiles omit process-launch and fork imports. An excluded case must require a child OS process to supply its result. |
| Host paths outside the configured file store | The WASI adapter can access preopens and the browser adapter serves its virtual file store. Tests of ordinary Lisp file operators run with the sandbox fixture. A case qualifies for exclusion only if it requires a host-specific service the fixture cannot supply. |

Record an exclusion per exact test or benchmark identifier in a reviewed,
versioned manifest. Each row records the suite revision, affected profile,
required capability, and reason. Match names exactly. A missing result, a
trap in supported code, or a failure of an ANSI requirement cannot justify
an exclusion. Keep `unsupported-platform` as a distinct reported disposition.
An exclusion may apply to a test harness operation while the corresponding
portable Lisp behavior remains in scope.

## Open questions

- Freeze guest tag encoding, exact root slot and closure-call layouts, and
  the compatible Lisp artifact format with the lowering and loader owners.
- Choose the collector, growth, and collection policies through the C-2
  comparison.
- Pin the exact Wasmtime and Rust target toolchain for V16. Evaluate a WASI
  component profile after the command-module profile meets its gate.

## Handoff

1. Produce WASI and browser artifacts from the same compiler revision
   and guest runtime. Validate both with the features declared for the
   selected collector and with SIMD128 disabled. Audit the import lists.
   Run the same scalar workload under Wasmtime and each browser floor and
   compare the results. Assert the absence of the native SB-SIMD packages
   and feature keywords. In the browser, initialize the runtime, evaluate
   a closure and a multiple-value expression, catch a Lisp condition,
   and read and write a file in the virtual store. Check the documented
   conditions for unsupported extensions.
2. In each host, `COMPILE-FILE` a common-profile closure factory and
   `LOAD` its artifact in a fresh runtime on the other host. Require
   the same captured value, multiple values, and non-local cleanup order
   in both directions. Repeat with an incompatible version, ABI, or
   required profile. A rejection leaves a sentinel definition intact and
   executes no top-level initializer.
3. Force collection across generated calls with live locals. Check cycles,
   retained handles, closure captures, EQ identity, weak reachability,
   cleanup order, and catchable heap exhaustion. Record the chosen mode's
   rooting, layout, and lifetime checks under FR-RS01, FR-RS02, and FR-RS06.
4. Run the complete pinned ANSI test inventory on native NCL and NCL under
   Nix-provided Wasmtime with the same NCL revision, test policy, and
   equivalent fixtures. Before running V16, M-8 records the reference
   Linux x86-64 AC-1 policy and native ledger in the input manifest. Require
   AC-1 evidence from the same NCL revision for all native targets and
   policies against the same-day latest SBCL before applying Wasmtime
   exclusions. Record suite and runtime revisions, effective flags, and
   one outcome per inventory name on each target. Reject a
   duplicate, missing, or unexecuted supported name, any harness error,
   timeout, or execution trap. On both targets, evaluate and compile a
   closure that captures 4, takes an argument, and returns their sum and
   the argument as two values. Call it with 3 and require 7 and 3. Compile
   a file that defines the closure factory, load the artifact in a fresh
   runtime, and repeat the check. Compare passed-name sets after
   subtracting the reviewed Wasmtime exclusion rows from both sets.
   Require a nonempty compared native pass set, including `CAR.1` from
   the pinned inventory, and a zero symmetric difference. Publish both
   difference sets, the full outcome ledger, and the exclusion manifest.
   Record the separate SBCL-to-NCL comparison from `conformance/README.md`
   as supporting evidence when available.
5. Run the pinned `cl-bench` suite under the WASI command adapter. Require
   a nonempty inventory from the shared runner's `DEFBENCH` registrations
   and at least one supported benchmark after reviewed exclusions. Require
   exactly one disposition per registered name and a completed valid
   result for each supported name. Reject duplicate, missing, and
   unregistered results. Record the artifacts and Wasmtime command line
   for V16. D-34's separate native gate uses its existing 64 benchmarks,
   `WALK-LIST/MESS` exclusion, and normalization procedure.
