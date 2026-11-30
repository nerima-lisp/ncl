# MIR equality saturation

FR-M03 and D-18 require equality saturation for the 1.0 optimizer. An e-graph
groups equivalent expressions into equivalence classes. Equality saturation
adds equivalent forms to those classes until it reaches a fixed point or a
budget. The optimizer then chooses one form to emit as MIR.

## Decisions

### Pass placement

Add **M025** between the MIR cleanup (M020) and target instruction selection
(M030) entries in the existing schedule. Run it once per function, outside
the cleanup fixed point. Use the optimizing path in a single-tier compiler
and tier-1 only once tiering is available (D-33, FR-M02). Register M025 as
a distinct opt-bisect ID. The current MIR optimizer's fixed point runs
SCCP, type/effect analysis, direct-call inlining, GVN, and DCE
(`packages/compiler/opt/src/manager.rs`, lines 42–49 and 96–103). M025
consumes the resulting verified MIR and runs the MIR verifier again
before instruction selection.
[Existing compiler pass schedule](compiler-pipeline.md#stable-pass-ids-and-order)

HIR keeps Lisp types, policy, declarations, and source-level condition
semantics. Lowering makes the selected representations and condition edges
explicit. At that boundary a raw machine integer and a tagged Lisp value have
different MIR types. A rewrite can state its exact width and arithmetic
semantics while leaving Lisp type checks and overflow paths in place. HIR
retains known-function and sequence transforms, type and effect inference, and
policy-driven check insertion.
[HIR and MIR boundary](compiler-pipeline.md#hir-and-mir-boundary)

### Eligible regions and extraction

Build an e-graph for each straight-line region within one basic block. The
initial allowlist covers single-result, total, unboxed integer operations with
defined fixed-width semantics. In current MIR, `Prim::FixnumAdd`,
`Prim::FixnumSub`, and `Prim::FixnumMul` with no condition edge take and return
`I64` (`packages/ir/src/verify_detail.rs`, lines 244–256). The native backends emit
raw 64-bit arithmetic for these operations
(`packages/codegen/src/target_x86_64_lowering/primitives.rs`, lines 166–174,
and `packages/codegen/src/target_aarch64_lowering/primitives.rs`, lines
199–229). For this allowlist, add, subtract, and multiply produce the low `w` bits of the mathematical result at
width `w`. Generic Lisp overflow and tagged fixnum range checks belong to the
checked paths. Keep checked builtins and boxing conversions outside the graph.
[Native lowering contract](native-backend.md)

Keep every value used outside the region available with its original type.
Preserve the origins of its consumers and unchanged definitions. Use
dominating SSA values and integer constants as leaves. The
allowlist governs admission because a primitive's broad purity flag can also
cover memory reads. End a region at every instruction outside the allowlist,
including explicit SIMD operations and points that record a tiering
continuation. Exclude definitions of GC roots, deopt and OSR state operands,
and the dependencies used to materialize them. Preserve
control flow, effect order, check targets, safepoint locations, metadata, and
debug provenance. Invalidate any dependent facts changed by the rewrite and
recompute them before use.
[Tier transfer state](tiering.md#deoptimization-and-continuation-identity) ·
[SIMD operation and memory semantics](simd.md#memory-and-representation)

Track instruction origins separately from the SSA values a rewrite returns.
If `(x - y) + y` is replaced by the existing value `x`, keep the origin of
`x`'s definition and the origins of its consumers. Removed operations can
remain in the pass trace. They contribute no instruction or line ranges.
Give a new instruction the file, form, span, and expansion and inline
ancestry of the operation it represents when extraction can identify that
origin. Otherwise retain its function and PC identity without assigning a
source line. Build final source ranges from instructions that survive layout.
[HIR source locations](hir.md#source-locations) ·
[Debug source identity](debug-info.md#function-and-source-identity)

Assign stable IDs to rules and enumerate regions, matches, and candidates in a
stable order. Use finite per-function work and per-region iteration and node
budgets. Evaluate the cost of the original region and each candidate under the
same model, counting shared instructions once and including values that other
uses keep live. Extract an acyclic, well-typed candidate only when it strictly
improves cost. Resolve equal candidate costs by stable structural order. Check
dominance, preservation of region outputs and metadata, and MIR validity
before committing the replacement. Keep the current region when it hits a
budget or has no eligible candidate. If the function budget runs out, keep
completed replacements and leave the remaining regions intact. Surface any
verifier error through the pass manager and keep the input module.

### Rule admission

Each rule specifies its ID, typed left and right expressions, operand and
result widths, arithmetic semantics, and preconditions. Apply it only when
the matcher can establish every precondition from constants or verified facts
that dominate the region. For example, `(x - y) + y` equals `x` in arithmetic
modulo `2^w` for every positive width `w`. This reasoning relies on both
operations having that modular semantics.

Use an independent reference evaluator for the finite check. For each rule
with the initial integer signature, enumerate every operand bit pattern at
widths 1 through 4, including the bindings of constant metavariables.
Instantiate the same modular operator semantics at these test widths, even
when the production rule can match only `I64`. Check production type and
width eligibility on MIR fixtures. Interpret
signed operands as two's-complement when a predicate uses signed order.
Evaluate both sides on every binding that meets the semantic precondition and
compare the declared result type and bits. Record enumerated and applicable
counts and fail if the applicable count is zero across the matrix. Exercise
both accepting and rejecting inputs for each conditional rule, including any
precondition on types or widths. If a future rule's signature cannot be
instantiated in this matrix, it needs an explicit exhaustive reduced-width
model with applicable cases before admission.

Report a mismatch with the rule ID, width, operand binding, and both results.
Keep the evaluator's semantics independent of the production matcher,
constant folder, and extractor. Small-width enumeration detects mistakes
within that domain. Admission also requires a width-general argument or a
proof at every production width that the rule permits, including its
precondition. Treat an unproved rule as disabled.

The mutation check replaces the test copy of `(x - y) + y → x` with
`(x - y) + y → y`. Run the same independent check against the selected
mutated rule and require a counterexample.

### SBCL comparison

SBCL tries known-call optimizers and an ordered list of transforms in IR1. Its
`LOGAND` identity transform checks that the operand's inferred range fits
within the constant mask before replacing the call. Its modular `LOGAND`
optimizer derives a width from result bounds and selects a supported modular
representation before narrowing operands. NCL retains the same discipline of
checking type and width preconditions. NCL's M025 groups alternatives over
lowered MIR and selects the lowest-cost eligible result among the extracted
candidates when saturation reaches a fixed point within budget.
[SBCL `src/compiler/ir1opt.lisp` lines 1539–1574](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/ir1opt.lisp#L1539-L1574)
[SBCL `src/compiler/srctran.lisp` lines 5609–5621](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/srctran.lisp#L5609-L5621)
[SBCL `src/compiler/modarith.lisp` lines 399–429](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/modarith.lisp#L399-L429)

## Rejected alternatives

- Saturate HIR. HIR must account for generic arithmetic, Lisp conditions, and
  caller policy. Applying a machine-width identity there would require
  recreating the representation and check facts that lowering already produces.
- Saturate after instruction selection. Encoding and register constraints
  would put backend-specific semantics into the rule catalog and require
  separate verification. Existing machine peepholes handle those choices.
- Saturate a whole function, including control flow and effectful operations.
  That scope would require equivalence over memory, exceptions, and safepoint
  state. Block-local integer regions give the first lane a direct value oracle
  and keep those effects explicit.

## Open questions

- Choose work, iteration, and node caps from compiler measurements under the
  existing performance gates.
- Choose the initial cost weights and report which rules yield a cheaper
  extraction on each native target.
- Require a separate semantic contract before admitting floats, vectors,
  checked arithmetic, or expressions that cross block boundaries.

## Implementation handoff

- M-3 registers M025 on the verified optimizing compilation path. A fixture
  reaches M025, records a successful extraction, and emits fewer pure
  operations for that region. The same fixture with M025 disabled preserves the
  original form at the pass boundary. Exhaust a budget partway through a
  function and verify that only earlier completed regions can change. Repeat
  the same compilation and compare the extracted MIR and pass outcome for
  deterministic results.
- Publish the per-rule manifest with rule IDs, the selected rules for each
  run, enumerated and applicable counts per width, the production-width
  argument or proof, and fixtures for accepted and rejected preconditions.
  Include the mutation run's failing status and counterexample with width,
  binding, and both results.
- For each rule, generate well-typed MIR with the left side, round-trip it
  through the IR printer and parser, and verify it. Exercise the rule and assert
  its application on an eligible fixture. Round-trip and verify the resulting
  MIR, checking structure, types, and region interface. Compare original and
  rewritten behavior with the independent evaluator, including production-width
  edge inputs. For a conditioned rule, show that the matcher rejects an
  otherwise matching input whose precondition is false or unknown. This is
  the per-rule IR round-trip property required by FR-M03 and FR-008.
- Exercise regions next to a generic integer overflow fallback, a type-error
  edge, and a retained safepoint. Compare fallback results and signalled
  conditions with M025 disabled and enabled. Verify the safepoint's roots in
  both cases. When tiering metadata is available, compare a retained deopt or
  OSR state operand across the same two configurations.
- Compile a fixture with M025 enabled and disabled under the same debug
  policy. Use an inlined callee with `(x - y) + y` and source-bearing
  operations that survive the rewrite in both caller and callee. Confirm
   extraction from the pass trace. Record the mapping from each surviving
   MIR origin in the fixture to its final code-relative native PCs. Use the
   mapping to check the emitted source tables instruction by instruction and
   compare file, form, span, and inline call-site ancestry. Require no synthetic
   range for the eliminated arithmetic and preserve the origins of `x` and its
   surviving uses.
- Compare cl-bench with M025 enabled and disabled using identical inputs and
  compiler settings otherwise. FR-M03 and FR-008 require no worsening of the
  geometric mean. Apply D-34's selection of 64 benchmarks and its normalization
  for timings below 3 ms. The separate release criterion AC-3 requires a
  geometric mean at or below SBCL's and each benchmark within 1.5 times SBCL's
  time. D-16 requires measurement against the latest SBCL on the same day.
