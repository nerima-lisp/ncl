# SIMD API and native lowering

FR-M04 makes the SIMD API a release requirement. It covers the public
`sb-simd` surface with AVX2 lowering on x86-64 and, under plan fact-check
correction 2, `SB-SIMD-ARM64` and NEON lowering on AArch64. SBCL added ARM64
support in 2.6.7. Pin the latest SBCL at each acceptance run (D-16, D-29).
The source links here use SBCL 2.6.10 as design evidence.
[SBCL release notes](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/NEWS#L197-L207).

## Decisions

### Lisp API

Loading the `SB-SIMD` contrib supplies the reference's public packages
and exports on each native target. Preserve each symbol's home package
and re-export identity. Match type bindings, function and macro
signatures, `SETF` places and writes, and constant bindings and values.
For example, `SB-SIMD:MOST-POSITIVE-F32` is the largest finite single float
and `SB-SIMD:+U64-TRUE+` has all 64 bits set. The x86-64 packages include
`SB-SIMD-X86-64` and `SB-SIMD-AVX2`. AArch64 provides `SB-SIMD-ARM64` and
`SB-SIMD-NEON`. Follow the [extension registration contract](extension-api.md)
for ownership and registration. FR-M04 governs target coverage.
Advertise NCL as `:ncl` (D-15).

[Common package and dispatch export](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/packages.lisp#L270-L326).
[x86-64 AVX2 package](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/packages.lisp#L1759-L1768).
[ARM64 and NEON packages](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/packages.lisp#L2646-L2671).

A pack of type `X.Y` has `Y` ordered lanes of scalar type `X`. The
initial type set includes binary32 and binary64 floats and signed and
unsigned 8-, 16-, 32-, and 64-bit integers. The reference defines the
legal widths and any additional types per package. `MAKE-X.Y` constructs
lanes in argument order. `X.Y-VALUES` returns them in that order as
multiple values. Operations that accept an implicit cast apply the
reference cast, including scalar broadcast. Bit reinterpretation
preserves the low bits, zero-extends when the destination is wider, and
truncates when it is narrower. The compatibility inventory must capture
numeric casts, bit casts, and arities separately.
[SBCL pack and cast semantics](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/sb-simd.texinfo#L10-L76).

Integer operations use each operation's signedness and overflow behavior,
including wrapping and saturating variants. Comparisons produce lane masks
with all bits set for true and all bits clear for false. Float operations
preserve the reference operation's evaluation order, rounding, signed zero,
and NaN behavior where observable on the target. A scalar lowering must
implement the intended pack operation, including shuffles, masks, and
cross-lane reductions. It must preserve the reference's condition behavior
and the order of operand evaluation. Fused and unfused operations have
separate semantics.
[NEON wrapping and saturating addition](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/instruction-sets/neon.lisp#L155-L173).
[SBCL reducers, rounding, and masks](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/sb-simd.texinfo#L78-L156).

### Memory and representation

Array operations read or write a contiguous pack in storage order from
the requested element of a specialized array. For `X.Y-AREF`, all
subscripts must be valid and the full pack must fit on the last axis.
`X.Y-ROW-MAJOR-AREF` checks the full span against total array size and can
cross a row boundary. Resolve displacement before accessing storage.
Check subscript and offset arithmetic and the full pack span at every
safety level. An invalid array index or span signals
[`TYPE-ERROR`](conditions.md#error-to-condition-mapping) with the
offending index and its admissible type or range. The multidimensional
last-axis range accounts for the pack width. SBCL subscript checks can
depend on its compiled safety policy.

Ordinary array access supports unaligned starts. Non-temporal and
system-area-pointer (SAP) operations have their own alignment and
availability rules. NCL also requires a live tracked SAP region. Hold the
validated region live through the access. Use the scalar SAP error
mapping (`packages/ffi/src/memory.rs`, lines 104–157) with a typed memory
reason such as `UnknownRegion`, `OutOfBounds`, `Misaligned`, or
`AddressOverflow`. Reject any failed validation before touching a lane.
Every rejected `SETF` leaves the destination bytes unchanged.
[SBCL subscript checks](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/define-arefs.lisp#L25-L85).
[SBCL array span and SAP forms](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/define-vrefs.lisp#L28-L61).
[SBCL alignment rules](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/sb-simd.texinfo#L159-L188).

Recognize public operations by resolved symbol identity and keep their
types, checks, and memory effects in HIR, the Lisp-semantic IR. Lower to
typed MIR, the machine-oriented IR, before selecting instructions. The
native paths use 256-bit AVX2 registers and 128-bit NEON registers for
the corresponding pack widths. A pack may stay in registers or unboxed
spill slots within compiled code. Generic Lisp calls and escaping storage
use a boxed NCL value with a type and a pointer-free payload. Stack maps
classify raw lanes as non-pointers and track live boxed pack references
and array owners as roots. Derive interior pointers from the rooted
array after each safepoint, as required by the moving heap in the
[GC interface](gc-interface.md). Follow the [compiler pipeline](compiler-pipeline.md),
[native backend](native-backend.md), and [object layout](object-layout.md)
contracts. Automatic vectorization is optional.
[SBCL x86-64 register moves and boxing](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/x86-64/simd-pack-256.lisp#L73-L129).
[SBCL ARM64 register moves and boxing](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/arm64/simd-pack.lisp#L77-L148).
[SBCL NEON pack types](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/instruction-sets/neon.lisp#L3-L17).

Use the [tier transfer contract](tiering.md#deoptimization-and-continuation-identity)
for any live pack at a deoptimization or OSR point. Explicit SIMD operations
form boundaries for [MIR equality saturation](egraph.md#eligible-regions-and-extraction).

### Availability and dispatch

`SB-SIMD:INSTRUCTION-SET-CASE` selects the first clause for which all
named sets are available. With no eligible clause it signals the
compatible error. Portable callers can supply a `:SB-SIMD` clause with
scalar code. A direct call to an unavailable named instruction signals
the same condition as the reference. When a set is available, NCL may
implement an operation with a native instruction, an equivalent
instruction sequence, or scalar code that preserves its semantics. The
The instruction families in the handoff are mandatory on capable hosts.
Record other operations that use scalar lowering. The full compatibility
gate includes the other sets and widths in the pinned SBCL release.
[SBCL runtime clause order and startup hook](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/instruction-set-case.lisp#L42-L86).
[SBCL unavailable instruction condition](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/missing-instruction.lisp#L8-L35).

Build availability from the current target and runtime capabilities.
On x86-64, AVX2 entry requires CPUID support for AVX and AVX2, OSXSAVE,
and XCR0 with both XMM and YMM state enabled. Read XCR0 only after
checking OSXSAVE. On AArch64, NEON entry requires the platform's
userspace Advanced SIMD capability or an OS ABI guarantee. Treat a missing
or unknown capability as unavailable when selecting a clause or checking
a direct call. SBCL's examined AVX2 predicate checks CPUID and the ARM64
predicate treats NEON as part of the target.
[SBCL CPU detection](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/cpu-identification.lisp#L33-L39).
[SBCL NEON detection](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/code/cpu-identification.lisp#L165-L166).
[Intel architecture manual, volume 1 §14.3](https://cdrdv2-public.intel.com/874240/325462-090-sdm-vol-1-2abcd-3abcd-4.pdf).

Establish dispatch before any feature-specific entry becomes callable,
and rebuild it after image restore. Code specialized for the build host
must enter through a capability check or carry the required capabilities
for load-time rejection under the [FASL and image contract](fasl.md).
An unchecked native address or a host's cached feature decision cannot
serve as serialized dispatch state.
[SBCL image dispatch rationale](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/sb-simd.texinfo#L210-L230).

The [WASI and browser releases](wasm-target.md) omit the native
`SB-SIMD` contrib, packages, and feature keywords. They compile ordinary
Lisp array and numeric code to scalar Wasm and require no SIMD128.

## Rejected alternatives

- **Reuse SBCL's object and code layouts.** SBCL uses separate
  VOP register classes for packed values and descriptors. NCL's tagged
  values, stack maps, and calling convention own those boundaries.
- **Expose only a single architecture-independent pack API.** FR-M04
  includes packages and operations whose signatures, masks, and lane
  widths vary by instruction set. Existing callers can select those
  packages explicitly.
- **Use scalar emulation for an unavailable direct instruction call.**
  This changes both observable dispatch and the condition the reference
  signals for the call. Use the portable clause for an explicit fallback.
- **Select instructions from the compiler host's architecture alone.**
  x86-64 register-state support and load-time capabilities can differ
  from build-time capabilities.

## Open questions

- Native instruction coverage beyond AVX2 and NEON, and the cost model
  for choosing equivalent sequences or scalar lowering.
- The boxed pack widetag and FASL representation for pack literals.
  The ABI lane must assign them before serializing such literals.
- Whether to serialize guarded variants alongside baseline code or
  regenerate them after load. Either choice must honor feature validation.

## Implementation handoff

- Use C-5's per-target inventory for the pinned SBCL. Compare exports,
  implementation bindings, symbol identities, and home packages for
  re-exports. Exercise type bindings, function signatures, macro expansion,
  and `SETF` places. Compare constant bindings and values, including integer
  masks and floating-point limits. Record ISA availability and expected
  missing-instruction conditions.
- Run that revision's `sb-simd` suite on SBCL and NCL on the same day in
  comparable x86-64 and AArch64 environments, including macOS ARM64.
  Record the release and exact source revision, target, feature state,
  and per-test pass, fail, and skip IDs. FR-M04 requires the same
  passing test set on each target. Keep platform-excluded and
  feature-gated cases visible. Count a pass only if the test body
  executes at least one assertion and every assertion passes. Map harness
  probes of SBCL internals to the corresponding NCL facility and keep
  each assertion and test ID. Record probes with no equivalent as gaps.
  [SBCL package tests also check VOP registration](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/test-suite/test-packages.lisp#L5-L29).
  [SBCL counts a test before checking its availability](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/contrib/sb-simd/test-suite/test-suite.lisp#L60-L93).
- On capable x86-64 and AArch64 hosts, execute each operation below
  with nonconstant inputs. Record its ID, native dispatch, result, and
  the disassembled instruction family in the executed body.

  | Family | AVX2 host | NEON host |
  | --- | --- | --- |
  | Wrapping add | `SB-SIMD-AVX2:U32.8+`, YMM `vpaddd` | `SB-SIMD-NEON:U32.4+`, vector `add` on four 32-bit lanes |
  | Unsigned saturation | `SB-SIMD-AVX2:U8.32-SAT-`, YMM `vpsubusb` | `SB-SIMD-NEON:U32.4+-SATURATING`, vector `uqadd` on four 32-bit lanes |
  | Equality mask | `SB-SIMD-AVX2:U32.8=`, YMM `vpcmpeqd` | `SB-SIMD-NEON:U32.4=`, vector `cmeq` on four 32-bit lanes |
  | Array pack load and store | `SB-SIMD-AVX:U32.8-AREF` and its `SETF` form, YMM memory moves such as `vmovdqu` | `SB-SIMD-NEON:U32.4-AREF` and its `SETF` form, 128-bit moves such as `ldr` and `str` with Q registers |

  Under a test capability mask, verify portable clause selection and
  absence of disabled native execution. Check first-applicable clause
  order, direct-call errors, and the error when no clause applies.
- Compare native and scalar results for wrapping, saturation,
  comparison masks, lane order, float edge cases, and reductions.
  Exercise unaligned and displaced arrays, the last valid span, and
  multidimensional and row-major access. Reject a negative index, a
  pack extending past an array, an untracked SAP, and a pack extending
  past a tracked SAP region. Match each typed error and compare the
  complete destination bytes before and after rejection. Read untracked
  test storage through its owning fixture. Force collection with boxed
  packs and raw lanes live and verify results and safepoint maps.
- Load or restore code under a compatible and an incompatible
  capability set. Observe recomputed dispatch for portable artifacts
  and rejection before publication for artifacts that require a
  missing feature.
- M-8 verifies the [Wasm release fixtures](wasm-target.md#handoff) with
  native SB-SIMD exports unavailable and SIMD128 disabled.
