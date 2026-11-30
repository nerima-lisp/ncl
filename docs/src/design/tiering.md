# Native tiering, deoptimization, and OSR

This contract defines tiering for the native compiler (C-2, D-33, FR-M02).
Deoptimization restores a running optimized activation to the baseline tier.
On-stack replacement (OSR) transfers an already running baseline activation
to optimized code. Both transfers preserve the Common Lisp behavior of the
activation, including effects that preceded the transfer. The [WebAssembly guest](wasm-target.md) has a
separate execution path outside native tiering.

## Decisions

### Tier selection and code publication

Tier-0 compiles native code for initial calls, including code compiled by
`EVAL` (D-33, N7-D04). It preserves the selected optimization policy and
records bounded type feedback at selected operation and call sites. Entry and
loop-backedge counters track hotness independently. Call-site inline caches
record the observed callable and its version for a named call, then use the
normal dispatch path on a miss. Feedback from a call or operation describes
what happened on that execution. A subsequent execution establishes any
assumption it uses by a guard or a static proof.

Tier-1 compiles a specific function version when either hotness counter
crosses its threshold, the policy permits speculation, the relevant feedback
supports an implemented specialization, and the compilation budget admits the
request. A loop request also identifies the OSR header. The thread keeps
running tier-0 while an optimization request is pending. Coalesce pending
requests by definition version and entry, with a separate entry for each
eligible OSR header. Cap retries after guard failure or budget exhaustion.
Missing feedback, exhausted budget, and failed compilation leave the
baseline entry callable.

A compiled definition owns its tier-0 entry and its optional tier-1 entries.
Changing tiers within that definition preserves the identity of the function
object and closures. Redefinition updates the symbol's function cell. A saved
function or closure still invokes its own definition. Named call caches must
acquire the current function-cell binding before using the cached target.
The call holds the acquired target live through the call, including when a
concurrent redefinition updates the cell after that acquisition.

A function object or closure keeps its definition's entry descriptors
reachable. Each published normal or OSR descriptor has a strong, traced
reference to its `CODE` handle, including entries that have never run.
The baseline handle remains reachable through the definition. See
[code retirement](code-space.md#code-retirement-and-the-heap-collector)
for the root rules during publication and invalidation.

Use [code-space publication](code-space.md#publication-and-concurrent-calls)
to prepare and validate native bytes, stack maps, and transfer metadata
before exposing either kind of tier-1 entry. Recheck the function version
and dependency versions at publication. Release-publish normal and OSR entry
descriptors to acquiring readers only after the code registry is active
and the collector can trace their handles. Reject a stale compilation
result. Remove an invalidated descriptor from dispatch before admitting
any further entry that depends on the stale fact. Drop its strong reference
only after acquiring readers hold their own root or lease or abandon the
entry. An active frame must acquire and retain a valid snapshot through
each use of a mutable assumption, or synchronize the guard and use with
the invalidating update. Disable the specialization if neither is possible. A cooperative
poll that observes invalidation and returns normally transfers to the
matching baseline continuation after poll handling and before the next
operation. Outstanding activations, saved return PCs, and transfer readers
keep retired code and its metadata alive under
[code retirement](code-space.md#code-retirement-and-the-heap-collector).

### Deoptimization and continuation identity

Tier-0 identifies each continuation by function version and exact
control-flow position, such as before a generic operation, after a call,
or after a poll. Each transfer site refers to a continuation and has a
frame-state map from its native locations to the baseline state. The map
records the following:

- The baseline code handle, continuation ID, and logical frame, including the
  closure environment and its live captured bindings.
- The locations and representations of live arguments, locals, temporaries,
  and any pending multiple-value result. This includes its count and order.
- The dynamic binding boundary and active handler, catch, and cleanup
  references. A transfer preserves those activation boundaries and the
  caller's return continuation.
- Recipes for boxing unboxed scalars and locating existing tagged objects.
  Recipes preserve the identity of existing Lisp objects and aliases.
  The verifier rejects a transfer with missing inputs, an unsupported
  representation, or an unrepresentable control state.

On guard failure, reconstruct the inputs and resume tier-0 just before
the generic operation whose specialization failed. Earlier effects have
already committed. If a guard checks the results of a normally returning
call, use a post-call continuation with those results already stored.
A pending non-local exit follows the Lisp unwinder. An inherited optimized
destination checks its generation under the fork rules below.

A speculative type or overflow guard transfers to the baseline operation,
which computes its result or signals its normal condition. Only
language-required type checks under the selected safety policy call
[`ncl_signal_type_error`](conditions.md). A fixnum-add guard encountering
a bignum resumes generic `+` and returns the correct sum without a type error.
[HIR control flow](hir.md#variables-functions-and-control-flow) ·
[Calling convention](calling-convention.md)

The first implementation supports one logical Lisp frame per physical
frame at a transfer point. It can guard value-local specializations such
as fixnum arithmetic with checked overflow and use version-checked inline
caches for named calls. Disable speculation at sites that require
reconstructing inlined frames, materializing virtual objects, or creating
or removing unwind records during transfer. Dynamic scopes can remain active
when both sides use the same existing runtime records.

If an unboxed SIMD pack is live at a transfer, its destination state
requires a supported reconstruction recipe or an equivalent boxed value
kept live by the source frame. Exclude sites that cannot meet this condition.
[SIMD representation](simd.md#memory-and-representation)

### OSR entry

Place an OSR entry at an eligible single-entry natural loop header. Probe
from its baseline backedges after the safepoint poll and after all
loop-carried inputs for that edge are available. An OSR descriptor matches
the function version, header, and expected live-in layout. The entry state
includes loop-carried values, live locals and captures, the current
multiple-value state if live, and the same dynamic extent and return
continuation as the baseline frame. The successor starts at the header
before the next iteration's first operation, including any loop test.
Preheader effects and loop-body effects from completed iterations have
already run.

Validate the descriptor and entry guards while the baseline frame is still
valid. Keep following the ordinary header edge when the version,
representation, active control state, or live-in layout is incompatible.
Initially exclude irreducible loops and headers whose transfers would have to
change the dynamic binding or unwind records. The optimized entry and its
body follow the same guard and deoptimization contract as ordinary tier-1
calls.

### Garbage collection and fork

Both tiers use the native frame ABI and precise stack maps. The
[code-space PC lookup](code-space.md#code-retirement-and-the-heap-collector)
resolves the current PC of the innermost Lisp frame and the saved return
PC for each suspended caller under the backend's return-address convention.
Each resolution selects one live code range, its immutable code ID, and
a code-relative offset. Use that code ID for all metadata. Use the exact
safepoint continuation key for GC, the transfer site key for deoptimization,
and the consumer's instruction PC for debug and unwind. The offset bias for
range ownership does not change a map key. The frame's function object remains a
traced root and may already dispatch to a different tier. Bytes and
metadata stay live together through active PCs, saved return PCs, and
reader leases. Validate required maps before publication. Failure to
resolve a precise Lisp map prevents movement and reclamation. A failed
transfer lookup leaves the source frame intact.

Maps at transfer
points include every tagged input needed to reconstruct the destination,
including inputs whose only use is in a reconstruction recipe. Raw native
addresses and unboxed values stay outside the traced set. Keep source
locations mapped or register precise transition roots until destination
locations are populated and published. If boxing can allocate, put all
tagged intermediate values in registered roots first. Keep source and
destination code and metadata leased through the transfer. At every
collector observation, either a mapped frame or registered transition roots
account for the live Lisp state. Use the [GC interface](gc-interface.md) and
[thread safepoint protocol](threads.md) to publish that state. The
[Phase 1a backend](native-backend.md) snapshots only the top frame's header.
M-2 requires the full frame walk and register forwarding before enabling
transfers that depend on those roots.
The optimizing pipeline preserves transfer operands and their materialization
definitions during [MIR equality saturation](egraph.md#eligible-regions-and-extraction).

Concurrent and parallel marking use the same root handoff (FR-M01).
For managed stores in caches, metadata, and reconstructed objects, apply
the [card barrier rules](gc-interface.md#allocation-and-barrier-abi) and
the [SATB deletion rule](gc-concurrent.md#marking-and-generational-collection)
independently. Record the old referent before the store when SATB requires
it. Mark the card after the store when required by the remembered set.
Keep this sequence free of safepoints. Complete any batched card marks
before publishing the object. Publish reconstructed frames before
releasing source or transition roots. M-1 and M-2 verify this order in
the FR-T04 through FR-T06 models and trace replay.

#### Managed fork

The [GC fork handshake](gc-concurrent.md#fork-handshake) owns fork admission,
thread quiescence, restoration, and the shared trace. At
`fork_admission_closed`, close compilation submission and worker starts,
code publication, and new OSR and deoptimization transfers. Let admitted
work finish or cancel at a published boundary. An admitted transfer
publishes a fully mapped destination or leaves its source frame and
roots intact. If draining previously admitted execution requires a
transfer, finish it within that admission or reject preparation. Emit
`tiering_drained` after resolving all admitted work and sealing the code
registry. The GC handshake owns helper shutdown and restoration. Its
[signal controller start exception](gc-concurrent.md#fork-handshake)
allows only the controller during restoration. Tier work stays closed until
`admission_opened`.

The continuing child's `child_reset` advances the tier generation before
admission reopens. Retain active frames and their code IDs, metadata, and
roots. Discard inherited worker requests, counters, and inline caches.
New calls start in tier-0. An immediate or later return, a catch target, or
a cleanup entry in inherited optimized code checks the generation before
running any Lisp at the destination. On mismatch, take the code ID of the
inherited optimized frame being resumed and use the transfer map at its
destination PC to enter the matching tier-0 continuation. Preserve pending
values and unwind state already applied. Cleanup remains LIFO with one
execution per active record. Sites without these maps
remain in tier-0. Include the generation check and any transfer in the
common fork trace.

### FASL

`COMPILE-FILE` stores tier-0 native code and versioned reoptimization input
(FR-M02). The input carries semantic IR, continuation and loop IDs, and
policy and dependency information sufficient to compile validated tier-1
entries later. Serialize stable identifiers in place of process-local
addresses, caches, counters, and active frame state. The loader validates
the input within the existing [FASL load and rejection order](fasl.md#load-and-rejection-order),
publishes tier-0 code, and runs top-level records in order. Hotness in the
loading process can trigger later optimization. `LOAD` requires no
recompilation (FR-I02). The new payload requires a versioned reader and
writer under the [FASL compatibility rules](fasl.md#compiler-image-and-cache-compatibility).

### SBCL compatibility

SBCL 2.6.10 iterates optimization and type-check insertion in IR1, then
chooses native representations and assigns locations after IR2 conversion.
NCL likewise establishes Common Lisp types and checks in semantic IR and
chooses physical representations later.
[SBCL `src/compiler/main.lisp` lines 547–566](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/main.lisp#L547-L566) ·
[SBCL `src/compiler/main.lisp` lines 616–655](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/main.lisp#L616-L655)

SBCL's inspected component path emits assembly to FASL or core and then
drops the component data. Its debug records relate code locations to
source and variable liveness. NCL extends the native pipeline with
runtime feedback, executable transfer records, and FASL reoptimization
input (D-33, FR-M02).
[SBCL `src/compiler/main.lisp` lines 669–699](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/main.lisp#L669-L699) ·
[SBCL `src/compiler/debug-dump.lisp` lines 204–231](https://github.com/sbcl/sbcl/blob/ee8952af37ab5a2a2408e7bddd966f2a903ffe9d/src/compiler/debug-dump.lisp#L204-L231)

## Rejected alternatives

- A bytecode tier at launch would add a second execution engine and its frame
  and GC contracts before measuring the need. D-33 and N7-D04 allow it only
  after the measured native baseline misses the FR-I02 REPL latency budget.
- Restarting at function entry on guard failure can repeat mutations, I/O,
  or cleanup. A named continuation defines the exact point where generic
  execution resumes.
- An OSR entry at any native instruction would require recovery from
  partially evaluated forms and arbitrary register state. A loop header
  supplies known live-ins and a precise point between iterations.
- Replacing every reference to old code when a tier changes would leave
  live return PCs and captured function objects referring to retired data.
  Code-space roots and leases account for both.
- Running fork through an ordinary native-call boundary alone would leave
  the child with inherited worker and collector state that could refer to
  vanished threads. Managed fork establishes a coherent snapshot first.

## Open questions

- Set production call and backedge thresholds, feedback widths, retry
  limits, and compile budgets after the L0-3 latency and V7 measurements.
- Choose the in-memory transfer-map representation with codegen.
  The [FASL compatibility contract](fasl.md#compiler-image-and-cache-compatibility)
  owns disk format versions, feature requirements, and reader policy.

## Implementation handoff

| Owner | Observable completion condition |
| --- | --- |
| M-2 compiler and runtime | With deterministic thresholds, a cold call emits only a baseline-entry event. Crossing the call threshold emits one compile request, one publication, and a later optimized-entry event for that version. A stale result publishes no entry after redefinition. A retained function object and closure still call their original definition. |
| M-2 guards and OSR | Each implemented speculation site has a guard-success and a forced or natural guard-failure case (FR-009). The trace identifies the guard, source PC, continuation, and destination tier. Check that a failed fixnum guard resumes with the same bignum sum and condition log as baseline. One call to a long baseline loop records a backedge-triggered OSR entry. An incompatible entry records a refusal and runs the same iteration in baseline. Force deoptimization after successful OSR and compare values, condition behavior, and an effect log with baseline. |
| M-2 differential tests | Extend V3 across its existing optimization policies and use the V13 modes (tier-0, optimization enabled, tier-1 entered, deoptimization forced). Assert zero mismatches in returned values and counts, conditions, and applicable effects. Prove each forced mode entered its requested path with trace events. Include effect markers around failed guards, invalidation observed at a poll, call returns, dynamic bindings, handlers, catches, and `UNWIND-PROTECT` cleanup. Verify the next baseline operation runs once after poll handling. |
| M-1, M-2, and TLA+ lanes | Under V5/V13, collect at transition preparation and allocation as well as in optimized code. A moving collection must preserve all live object references and aliases. Fault injection that releases a source root before destination publication must fail trace validation. Model safepoints, frame transfers, and managed fork using the safety, liveness, and fairness checks of FR-T04 to FR-T06. |
| M-1 and M-2 published entries | Park a baseline activation before its eligible loop header. Publish a normal tier-1 entry and a separate OSR entry for that definition. With no compiler or external reader lease on either entry, require a full moving heap collection and code GC to complete before either entry runs. Call the normal entry and resume the parked activation through OSR. Check both published code IDs and compare values and effects with baseline. After invalidation, release the readers and frames, complete the retire epoch, and verify both former entries are reclaimable. |
| M-1, M-2, and FR-M09 | Hold two physical activations of the same function object in different tiers with different live slot layouts. After promotion, force moving GC and deoptimization with both activations on the stack. Check moved references and aliases. Use the release debug fixture to unwind both frames and match each GC, deopt, and external unwind lookup to that activation's code ID and exact metadata key. Test a saved return PC at the end of a range adjacent to a different code ID and require the caller's map. Reject a missing precise map before movement or reuse. |
| M-1 and M-2 barriers | Verify a card-elided overwrite that still needs a SATB deletion record, a managed overwrite with unknown generation that requires a card mark, and publication of an initialized old or large object after all batched marks. |
| M-1, M-2, and TLA+ fork | Replay the shared fork trace with compile, publication, and transfer contenders and an enabled signal controller. Require restored parent operation after an injected syscall failure. In a continuing child, test ordinary return and a `THROW` through an inherited optimized cleanup to an inherited catch. Check the new generation, baseline destinations, pending values, and once-only cleanup order. Replay must reject an inherited optimized resume before its generation check. |
| FASL lane and M-2 | Load a valid artifact with no compiler invocation in `LOAD`; later calls can publish tier-1 and deopt into the loaded baseline. Malformed transfer or reoptimization references fail before code becomes visible. The versioned reader enforces its declared compatibility policy. |
| M-2 performance | Show a cl-bench improvement with tier-1 enabled over the same build with tier-1 disabled (FR-M02). Report the same-day SBCL comparison under D-16 and V7. Use the D-34 benchmark selection and normalization. AC-3 requires a 64-benchmark geometric mean at or below SBCL's and each benchmark within 1.5 times SBCL's time. Apply the existing regression rule and REPL latency budget. |
