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
execute it in the guest runtime. `EVAL` runs forms in the guest, and
`COMPILE` returns a callable function using that bytecode path. `COMPILE-FILE`
serializes the bytecode and metadata, and `LOAD` reads source or validates a
guest artifact before installing definitions. Guest bytecode is portable
between the two hosts when its format version and guest ABI match. Both
kinds of compiled functions obey the guest closure-call ABI, including scope, multiple values,
and non-local exits. No host import compiles or instantiates generated code.

Keep one guest runtime for both profiles. Represent Lisp values with tagged
guest words, preserving numeric semantics independently of the wasm32
address width. Represent heap references as checked linear-memory offsets.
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

### Heap and collection

Use one unshared linear memory with an NCL-managed precise stop-the-world
collector for both profiles. Start with one mutator. Retain the logical
rooting, object layout, identity, and reclamation contracts in the
[GC and heap contract](gc-interface.md). The collector can enumerate only
roots made visible by the Wasm runtime. Lowering materializes every live
heap reference in a registered guest root slot across allocation or any
GC-capable call, then reloads moved values. Guest global roots and active
handles participate in the same walk. Model rooted handles with a branded
lifetime and verify lowering input, as required by FR-RS01 and FR-RS02.
Use compile-time layout checks for shared ABI fields under FR-RS06. Keep
any unsafe platform boundary in `ncl-sys` and document its invariants under
the [coding standards](coding-standards.md).

The guest can recycle storage within allocated pages and reports exhaustion
as a catchable Lisp storage condition. Report live, reusable, and committed
bytes separately. A collection can make memory reusable while the committed
page count stays constant. Native heap addresses, native safepoint registers,
and access to the engine's internal reference roots are outside the Wasm ABI.

### Allocation and reachability probe

The two WAT modules create a 32-node live list and then make and discard a
128-node list at each of 2,048 checkpoints. They check every node value
and the terminating null in both lists. The linear-memory arm copies the
live list into alternating 2,048-byte semispaces on each checkpoint and
reuses the old space. The WasmGC arm uses typed struct references and the
engine's collector.

The selection criterion was guest-controlled reuse inside a fixed linear
memory budget with WasmGC disabled, while preserving the same list
observations. The probe ran on macOS arm64 using Wasmtime 51.0.0 and
wasm-tools 1.263.0 from Nix.

| Observation | Linear memory | WasmGC |
| --- | ---: | ---: |
| Node allocation requests | 262,176 | 262,176 |
| Retained-list checksum | 1,081,344 | 1,081,344 |
| Discarded-list checksum | 16,908,288 | 16,908,288 |
| Stripped module size | 686 bytes | 427 bytes |
| Explicit collection checkpoints | 2,048 | Managed by the engine |
| Peak occupied bytes in a guest semispace | 1,280 | Engine heap occupancy unobserved |
| Committed linear memory | 1 page (64 KiB) | Module declares no linear memory |

Linear memory met the fixed-budget criterion. Disabling copying in the
same arm trapped at the allocation limit. Disabling WasmGC rejected the
typed-struct module at validation. The smaller WasmGC module delegates
allocation and tracing to Wasmtime. This probe leaves timing, process
memory, cycles, weak references, and browser behavior unmeasured.

The project-external scratch directory `/tmp/ncl-c2b-wasm-probe` contains
`linear.wat`, `wasmgc.wat`, and `run_probe.py`. The C-2b run report lists
a retained copy of these inputs under `reports/c2b-wasm-probe/` in the run
directory. Copy the three files to scratch. Use Python 3, GNU `timeout`,
and a `nixpkgs` input that provides the recorded tool versions. The
retained `nixpkgs.json` identifies the exact Nix input used on the probe
host. Run the following from the scratch directory.
`results.json` records each argument list, exit status, and stripped binary
size and hash. The positive outputs are `logs/linear-positive.stdout` and
`logs/wasmgc-positive.stdout`. The control diagnostics are in
`logs/linear-no-collection.stderr` and `logs/wasmgc-disabled.stderr`.

```sh
env CARGO_BUILD_JOBS=6 timeout -k 3s 45s nix shell nixpkgs#wasmtime \
  nixpkgs#wasm-tools --command python3 run_probe.py > results.json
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

- Use WasmGC for the first release. The probe ran successfully with WasmGC
  enabled. The first target requires guest-controlled collection and
  accounting on an engine with WasmGC disabled. Engine-managed objects
  would also require a separate plan for Lisp weak reachability and
  finalization. [WebAssembly 3.0 garbage collection](https://webassembly.org/news/2025-09-17-wasm-3.0/)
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
- Choose heap growth and collection policies from pressure tests with
  cycles, weak references, and exhausted memory. The probe uses a bounded
  single live list and does not prescribe the production algorithm.
- Pin the minimum browser versions and the exact Wasmtime and Rust target
  toolchain used by V16. Evaluate a WASI component profile after the
  command-module profile meets its gate.

## Handoff

1. Produce Wasmtime and browser artifacts from the same compiler revision
   and guest runtime. Validate both binaries with WasmGC disabled and audit
   their import lists. Run a browser fixture that initializes the runtime,
   evaluates a closure and a multiple-value expression, catches a Lisp
   condition, and reads and writes a file inside the virtual store. Check
   that unsupported extensions signal their documented conditions.
2. Exercise forced collection across generated calls and live locals.
   Check cycles, retained handles, closure captures, EQ identity,
   weak reachability, cleanup order, and catchable heap exhaustion. Record
   the root-slot, layout, and lifetime checks under FR-RS01, FR-RS02, and
   FR-RS06.
3. Run the complete pinned ANSI test inventory on native NCL and NCL under
   Nix-provided Wasmtime with the same NCL revision, test policy, and
   equivalent fixtures. Record suite and runtime revisions, effective
   flags, and one outcome per inventory name on each target. Reject a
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
   The SBCL-to-NCL inclusion scoreboard in `conformance/README.md` remains
   a separate check.
4. Run the pinned `cl-bench` suite under the WASI command adapter. Use the
   shared runner's `DEFBENCH` registrations from the pinned suite as the
   named inventory. Require a completed, valid result for every supported
   benchmark and a disposition for every exclusion. Record the artifacts
   and Wasmtime command line for V16. This check establishes execution and
   leaves the native performance baseline in place.
