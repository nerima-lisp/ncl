# Concurrent and parallel GC

FR-M01 adds parallel and concurrent marking to the page-based generational
heap on native targets. Both modes must work with SMP mutators and the
in-process fork semantics used by the SB-POSIX compatibility layer. M-1 builds
on the L1-4 [GC and heap contract](gc-interface.md) and the L4-1
[thread protocol](threads.md). The [heap contract](gc-interface.md#collection-roots-and-safepoints)
requires a stop-the-world collector first. The M-1 contract begins after that
collector passes V5.

The baseline uses an epoch handshake around collection in
`packages/sys/src/stw.rs`. Native entry in
`packages/sys/src/thread/native.rs` publishes a snapshot and puts the thread
outside the mutator quorum.

## Decisions

### Marking and generational collection

Keep the serial stop-the-world collector as a correctness oracle and a
fallback. Compare strong reachability and Lisp-visible behavior with serial
collection at equivalent safepoints. Introduce parallel marking first. Several
workers can trace the same epoch while every mutator is parked or GC-safe.
Each worker atomically claims an object before scanning it and publishes any
work it donates before reporting idle. The coordinator can finish an epoch
only after every worker is idle and every local and shared queue is empty.

Introduce concurrent marking for old-generation and large-object pages.
Mutators run during the mark phase. Start an epoch at a stop-the-world
safepoint, retire the TLABs, and publish the roots. Seed the mark frontier
from direct roots and from old or large referents encountered while tracing
young objects from roots and remembered cards. The remembered cards cover
paths that enter the young generation through old or large objects. Snapshot
membership covers initialized old and large objects published by that
boundary. Workers scan within that set and use stable addresses until
marking stops. Carry out minor collections, full movement,
weak processing, finalization decisions, and reclamation at stop-the-world
boundaries. If a minor collection becomes due, finish final remark at
the next stop-the-world boundary before running the minor collection.
On record loss or worker failure, use the fresh trace below.

The initial safepoint defines snapshot reachability from the published roots
and strong edges at that boundary, including paths through young objects. In
a normally completed concurrent epoch, mark every old or large object in
that strong closure. Snapshot-only targets stay live for the cycle. Preserve
their weak references and defer finalization until a later collection finds
them unreachable under the [heap rules](gc-interface.md#weak-references-finalizers-movement-and-lisp-api).

Use a snapshot-at-the-beginning deletion barrier during this epoch. Before
overwriting a strong managed slot, record its old referent if it belongs to
the epoch's snapshot. A mutator that turns a weak reference into a strong
handle records the acquired referent before exposing the handle. Publish
these records to the marker with release/acquire ordering. Preserve the
generational card barrier after the store. The managed reference store and
both barrier steps form a nonallocating, nonblocking sequence with no Lisp
safepoint. Generated setters, object setters, bulk stores, and any FFI
adapter that writes managed slots share this contract. Foreign code can write
managed references only through audited runtime operations. Apply the
[card elision and batching rules](gc-interface.md#allocation-and-barrier-abi)
independently of the SATB deletion rule.

A worker scans fully initialized reference slots through accesses that are
race-free with mutator stores. During final remark, stop mutators, retire their
TLABs, and flush mutator buffers. Rescan current roots and initialized objects
allocated since the initial snapshot. Before young movement or reclamation,
trace young objects from current roots and from retained or newly marked old
or large objects. Continue tracing across generation boundaries until no new
object is found. Exclude new allocations from the concurrent epoch's reclaim
set. If a barrier record is lost, a worker fails, or the coordinator cannot
prove closure, quiesce the workers and discard the partial mark. Complete a
fresh stop-the-world trace from current roots before clearing weak references,
queuing finalizers, moving objects, or reusing pages.

After marking, follow the heap contract for relocation reserve, pinning,
forwarding, weak entries, and EQ/EQL rehash. Dispatch finalizers and hooks
outside the stopped world and outside the fork handshake. The initial
implementation keeps relocation and sweep stop-the-world.

`ncl-sys` owns worker and epoch state, atomic heap accesses, and the Unix
boundary. `ncl-object` owns the typed root and managed-store interfaces.
Apply FR-RS01, RS04, RS05, RS06, RS11, and RS12 at those boundaries. Use
branded, thread-affine mutator handles, separate collector access types with
explicit `Send`/`Sync` assertions, and `#[must_use]` safepoint guards.
Keep `ThreadLayout` and codegen offsets statically checked. Keep raw
`Word` access inside kernel adapters and use `extern "C"` calls with
no unwind across the boundary.

### Fork entry points

The Lisp operation corresponding to `sb-posix:fork` returns the child PID
to the parent and zero to the child. It requires a process that can become
single-threaded before the syscall. A native thread in the GC-safe state
still counts as a live OS thread. NCL must establish exclusive control over
thread creation in the process through the syscall. Check that the caller is
the sole live OS thread after joining the runtime workers. An OS thread
enumeration by itself leaves a race with foreign thread creation. Reject
Lisp-continuing fork before calling the OS if an embedder or a foreign library
can create threads outside this protocol, if another Lisp thread remains
live, or if a finalizer or hook dispatch remains pending or active.

For process launch from a process with other threads, use `posix_spawn`
when its file actions and attributes express the launch. If the platform
needs an explicit fork for that launch, use the same GC quiescence handshake
and a child action list prepared in the parent. The child uses only audited
async-signal-safe operations up to `execve` or `_exit`. This path has no
Lisp callback, Rust allocation or unwinding, or worker startup in the child.
A fork from a signal handler or through an uncoordinated foreign call is
outside the supported entry points. The child restriction follows
[fork(2)](https://man7.org/linux/man-pages/man2/fork.2.html).

These compatibility cases use an actual fork of the caller's process:

| Consumer | Behavior to preserve |
| --- | --- |
| [cl-process-kit lifecycle tests](https://github.com/nerima-lisp/cl-process-kit/blob/f763ab2ef16f86785d5692dff974eca6d8b9e70a/t/lifecycle-test.lisp#L129-L154) | Fork after merely loading the library and again after shutting down its background executor. The parent reaps a child that exits successfully. |
| [nshell PTY test](https://github.com/nerima-lisp/nshell/blob/0a4ed683c59d3a2acc8adeac9490569531b786e9/t/integration/test-pty.lisp#L290-L313) | Fork a child that writes a readiness error byte to the inherited pipe and exits with status 127. The parent reports the setup failure. |
| [aitools store fault tests](https://github.com/nerima-lisp/aitools/blob/1ebf5526e33e140a93d6f55125fc512f56144d0a/t/support/store-fault-injection.lisp#L90-L108) | Run a captured Lisp thunk in the child before exit. The parent observes its exit status or terminating signal and can exercise recovery after a real child death. |

The parent retains the returned PID for its POSIX wait. The CLI signal
controller reaps only PIDs registered to its managed process API under the
[signal ownership rules](signals.md#signal-installation-and-ownership).

### Fork handshake

1. Serialize preparation through a process-wide gate. Reject a caller in a
   GC-critical region, native callback, or hook dispatch. Save the caller's
   signal mask and block only interrupt signals owned by the runtime. Keep
   synchronous fault handling active. Close admission to new GC epochs,
   mutator attachment, runtime thread creation, external managed
   entry, and [tier compilation, publication, and transfer](tiering.md#managed-fork).
   Emit `fork_admission_closed`. Let admitted tier work finish or cancel at a
   published boundary before parking its participants. Reject preparation if
   the work cannot drain with admission closed. Emit `tiering_drained` when
   the code registry and all frame transfers are in a published state.
2. Finish the active collection with its barriers still running. At a
   safepoint, retire TLABs, publish final barrier records, and finish any
   relocation or reclamation. Emit `gc_quiescent` with the completed epoch and
   empty barrier and mark queues.
3. Stop GC and compiler workers, the enabled [signal controller](signals.md#signal-installation-and-ownership),
   and other runtime helpers. Wake any waiter blocked in signal wait and
   stop it at an event publication boundary. Keep accepted events in the
   parent. Each helper releases runtime locks and emits or acknowledges
   `helper_stopped` with its role and stop mode. Lisp continuation requires
   all helpers joined, no pending or active finalizer or hook dispatch, and
   proof under thread-creation exclusion that the caller is the sole OS
   thread. Restricted exec permits parked helpers and GC-safe native
   threads with published roots and closed managed entry. Prepare the child
   actions and error channel in the parent. Emit `fork_ready` with the
   selected mode after its checks pass.
4. Call fork and record `fork_result`. In the parent, save its result and
   `errno` before cleanup. Enter parent restoration with the fork gate
   held and admission closed. Wake parked helpers and make joined GC and
   compiler workers eligible for lazy restart. Resume a parked signal
   controller or restart a joined one with the parent's retained queue
   and child-process records. If only some previous waiters have joined,
   finish joining them all before a restart. Restore the saved caller mask
   after the controller is ready. Emit `parent_restored`, reopen admission and emit
   `admission_opened`, then release the fork gate. Preparation failure
   emits `fork_rejected`. If admission was closed, restore acquired resources
   through the same parent path. An earlier rejection leaves admission
   unchanged and releases the fork gate. GC worker restart failure leaves
   serial collection available. On signal controller restart failure, stop
   and join any waiters started by that attempt while the gate is held.
   Keep ordinary admission closed and the runtime-owned signals blocked.
   Emit `parent_restore_failed` at the transition that enters the failed
   state and releases the fork gate. Reject further forks in that state.
   The native caller of the handshake receives a restoration error carrying
   the original result and saved `errno` if a syscall ran. If the syscall
   returned a PID, the native caller owns its wait. For Lisp-initiated fork
   this is the compatibility adapter. It reaps that child through native
   failure cleanup and reports the error without returning into Lisp.
5. In a Lisp-continuing child, preserve the caller's roots, frames, bindings,
   and live code metadata. Rebuild process-local synchronization and
   restore fork gate ownership to the caller with admission still closed.
   Register only the caller and discard copied worker queues, signal
   events, and parent child-process records. Advance the tier generation and
   emit `child_reset` before any Lisp continuation. Start the configured
   signal controller with a fresh queue, then restore the caller mask.
   Serial collection is available before lazy worker startup. Apply the
   [child JIT recording rule](debug-info.md#jit-registration-and-retirement)
   during reset. Emit `child_restored`, reopen admission and emit
   `admission_opened`, then release the child gate. If required restoration
   fails, emit `child_restore_failed` with admission closed and terminate
   the process outside Lisp. The parent and child each own their heap and
   GC metadata.
6. In a restricted exec child, run only the prepared native actions through
   `execve` or `_exit`. Use the prepared channel for setup and exec errors
   and the first-action trace. Inherited runtime admission stays closed.

During parent restoration after the syscall or rejection, and during child
restoration after `child_reset`, only the fork gate owner may start a
configured, fully joined signal controller. The owner keeps the control
signals blocked and authorizes one controller start attempt for that
restoration. The new waiters enter only the signal control loop. Lisp
thread starts, mutator attachment, and other helper starts require ordinary
admission. A parked controller resumes its existing waiters. The
restricted exec child has no restoration phase.

### TLA+ model and runtime trace

Model the composed safepoint, mark/barrier, and fork protocols under FR-T04
and FR-T05 in `specs/tla/`. Use a finite heap with strong and weak edges,
a nursery and an old generation, at least two mutators and two workers,
one native transition, and competing collection and fork requests. Model
root and queue publication, allocation publication, strong-slot overwrite,
weak acquisition, card marking, overflow fallback, tier admission and drain,
GC and signal control stop modes, and parent and child restoration. Track
fork gate ownership, ordinary admission, and controller startup and
readiness as separate state.

Check these safety properties:

- Every parked or native-safe mutator has a published snapshot for the
  handshake. Every scanned heap slot is initialized. The remembered set
  covers old-to-young edges when a minor collection consumes it.
- Capture the initial strong closure as model-only state. Normal closure
  marks snapshot and current strong reachability within the reclaim set.
  A lost record requires a fresh stop-the-world trace before weak clearing,
  finalizer enqueue, relocation, or reuse. Relocation or reuse requires
  that the worker scan phase has ended.
- The syscall requires drained tier work, a completed GC epoch, and helper
  acknowledgements under the closed gate. In Lisp-continuing mode, the
  caller is the sole OS thread at the syscall. The child advances its tier
  generation before returning to Lisp or unwinding. Restricted exec
  permits only the prepared child actions.
- A rejected preparation has no syscall. A failed syscall has no child.
  A controller starts under closed admission only for its gate owner's
  permitted restoration attempt after the prior waiters have joined. A
  parent restart failure releases the fork gate with admission still
  closed and preserves the syscall outcome in the restoration error. A
  child restoration failure exits with admission closed. Only a successfully
  restored process reopens admission and resumes Lisp.

Check liveness under fair scheduling, eventual safepoint polling or native
publication, and completion or rejection of the OS request, waiter stop,
and controller startup. An enabled collection can finish even when a fork
request arrives during marking. Every acquired fork gate eventually
releases in the parent, including on restart failure. A fresh collection
can finish in a successfully restored Lisp-continuing child. Document
these fairness assumptions in the TLC configurations.

Record GC and fork events at publication or linearization points. Include
the process, actor, event sequence, epoch or fork request ID, and any code,
object, or card ID needed to replay the transition. Record root publication,
barrier enqueue or overflow, mark closure and reclamation. For fork, follow
the event order above and use the same request ID and mode in the parent
and child. Record gate ownership, admission state, and controller startup
outcome at restoration transitions. A failed restoration must have no
`parent_restored` or `child_restored` event for that process and no
`admission_opened` or Lisp continuation. Record the child's first
continuation generation check or the restricted child's first native
action. Reject missing or overflowed traces and replay complete traces
against the TLA+ transition relation.

## Rejected alternatives

- Background moving collection would require a read or forwarding barrier
  for every dereference and a new contract for native pins and FFI
  handles. Concurrent marking keeps the existing relocation boundary.
- Card marking alone tracks intergenerational stores. It can lose the only
  snapshot edge when an old reference is overwritten during marking.
- A generic `pthread_atfork` hook cannot establish that foreign threads
  ceased creating OS threads or that inherited foreign locks will be
  usable. Application preparation belongs before the runtime's fork entry.
- Replacing all fork calls with spawn loses the inherited Lisp closure and
  heap exercised by the aitools child-thunk tests.

## Open questions

- Choose worker-count defaults, barrier buffer bounds, and worker wakeup and
  work-sharing policies from M-1 measurements.
- Confirm the process-wide thread proof and eligible FFI configurations on
  Linux and macOS. C-8 owns the Lisp compatibility name and condition
  mapping. The process implementation lane owns the platform spawn/fork
  primitive selection and any required child-side file actions.
- Set the M-1 pause target using L0-3 and M-1 measurements on the agreed
  workload. Use the V5 RSS cap in the [heap contract](gc-interface.md#heap-verification-and-stress-modes).

## Handoff

1. Land the L1-4 stop-the-world heap, V5 evidence for that heap, and the
   L4-1 thread boundaries before starting M-1. Pass the FR-RS compile-fail,
   static assertion, and no-unwind checks at the affected interfaces.
2. Pass TLC safety and liveness configurations. Replay serial, parallel,
   concurrent, and fork traces. Inject a dropped deletion record and a fork
   before helper acknowledgement. Require a model counterexample and
   rejection of each corresponding implementation trace.
3. Delete the sole initial strong edge to an old target before it is scanned.
   Normal closure keeps the target and its weak reference and defers its
   finalizer. A later full collection clears the weak reference and queues
   the finalizer once. Inject record loss and require a completed fresh
   trace before weak clearing, finalizer enqueue, or reuse. Repeat with
   a target still strongly reachable and with a weak-to-strong acquisition
   during marking. Check reachability, weak state, and callback counts.
   Exercise a card-elided overwrite that still records the deleted referent,
   an unknown-generation overwrite that needs a card, and an unpublished
   old or large object with batched card marks before its first publication.
4. Pass V5 in each collector mode with zero crashes or invariant violations.
   Exercise idle and active marking, competing collection, pending
   compilation, publication and transfer, the live signal controller, extra
   Lisp and unmanaged threads, and an injected syscall failure. Verify
   pre-syscall rejection when required, parent signal restoration and
   preserved syscall status, and a subsequent successful parent collection.
   Stop a controller whose waiters are blocked without sending a public
   signal. Inject controller restart failure in the parent after both a
   successful and a failed syscall, and in the continuing child. On targets
   with multiple waiters, fail after one has started. Check the saved fork
   outcome, cleanup of any partial start, gate state, and closed admission
   after each failure. Replay must reject any ordinary start during
   restoration and any subsequent Lisp continuation after failure.
   On Linux and macOS run the three compatibility cases and require
   parent and child collections, independent child signal delivery, and
   no Lisp entry on the restricted path. Run one raw fork child to exit
   before the parent restarts its controller and another to exit after
   `parent_restored`. Use fixture barriers to fix the order and observe
   each exit without consuming its status. Run the controller's
   registered-PID check before each caller wait. Require the caller's
   positive-PID wait to return each child's expected status once and
   report no child on a second wait. Verify that the controller
   never waited on either PID and still records a managed child's status.
5. Publish the mode, heap limit, worker count, workload, target, toolchain,
   and commands with the raw measurements. Report pause distributions,
   longest individual pause, full-cycle time, fork preparation latency,
   throughput, and peak RSS against the serial collector at equal settings.
   Check the measured pauses against the M-1 target and the required
   24-hour soak against the existing V5 RSS cap.
