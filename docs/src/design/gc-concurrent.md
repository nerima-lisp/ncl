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
collection at equivalent safepoints. Snapshot marking may retain otherwise
dead objects until a later full cycle. Introduce parallel marking first. Several workers can trace the
same mark epoch while every mutator is parked or in the GC-safe native state.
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
boundaries. If a minor collection becomes due during concurrent marking,
close the active mark epoch before starting the minor collection.

Use a snapshot-at-the-beginning deletion barrier during this epoch. Before
overwriting a strong managed slot, record its old referent if it belongs to
the epoch's snapshot. A mutator that turns a weak reference into a strong
handle records the acquired referent before exposing the handle. Publish
these records to the marker with release/acquire ordering. Preserve the
generational card barrier after the store. The managed reference store and
both barrier steps form a nonallocating, nonblocking sequence with no Lisp
safepoint. Generated setters, object setters, bulk stores, and any FFI
adapter that writes managed slots share this contract. Foreign code can write
managed references only through audited runtime operations. Generational
card elision alone cannot justify eliding the deletion barrier.

A worker scans fully initialized reference slots through accesses that are
race-free with mutator stores. During final remark, stop mutators, retire their
TLABs, and flush mutator buffers. Rescan current roots and initialized objects
allocated since the initial snapshot. Before young movement or reclamation,
trace young objects from current roots and from retained or newly marked old
or large objects. Continue tracing across generation boundaries until no new
object is found. Exclude new allocations from the concurrent
epoch's reclaim set. Snapshot reachability can retain objects until a later
full cycle. If a barrier buffer loses a record, a worker fails, or the
coordinator cannot establish closure, discard the partial mark result and
trace from fresh roots using the stop-the-world collector before reusing any
page.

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

### Fork handshake

1. Serialize preparation through a process-wide gate. Prevent new GC epochs,
   worker startup, mutator attachment, runtime thread creation, and entry
   into managed code from outside the participating threads. Reject admission
   if the caller is inside a GC-critical region, native callback, or hook
   dispatch. Save the caller's signal mask before blocking runtime interrupt
   signals for the handshake. Let an in-flight collection and its barriers
   run to completion before freezing their participants.
2. Reach a stable heap at a safepoint. Finish any relocation or reclamation,
   retire TLABs, and clear collection requests for the completed epoch. Park
   every GC worker at a point with empty local work and no runtime locks
   held. Join the workers for Lisp continuation. For a restricted exec
   child, parked workers may stay alive in the parent. Before the syscall,
   validate the chosen mode's conditions and precompute any child-side
   native actions. For Lisp continuation, recheck pending finalizer and hook
   dispatch after closing the epoch. Keep application callbacks out of
   preparation. After restoring normal operation, the parent can dispatch
   queued work through the usual GC path. A retry can fail while work is
   still queued.
3. In the parent, save the syscall result and `errno` before cleanup.
   Release the safepoint and gate, and restore worker admission. Wake the
   existing pool or make the joined workers eligible for lazy restart.
   Restore the caller's signal mask before returning if it changed. Use the same restoration after a preparation
   rejection or a syscall failure. If worker restart fails, keep the serial
   collector operational and report the failure through GC diagnostics.
   Preserve the syscall result even if a later worker restart fails.
4. In a Lisp-continuing child, preserve the caller's roots, frames, and Lisp
   bindings. Rebase process-local runtime state before returning zero.
   Start with only the caller registered, empty worker queues, no copied
   waiters or in-flight epoch, and freshly initialized collector
   synchronization state. Reopen the child's fork gate as part of this reset
   before accepting new runtime threads or work. Reuse only process-local
   synchronization objects released before the fork. Restore the caller's
   signal mask after child initialization. Allow serial collection
   immediately and start a fresh GC worker pool lazily. Keep forked heap
   and GC metadata private to each process.
5. In a restricted exec child, run the prepared action list without using
   the inherited runtime synchronization state. Report a setup or exec
   error through the prepared error channel and call `_exit` on failure.

At the syscall boundary, the heap must be in a completed epoch and all
participating threads must have made their last barrier records visible.
The fork gate excludes a new epoch and thread admission until the parent
restores normal operation. A preparation failure must release every gate
it acquired. A GC-safe native thread can remain alive for restricted exec,
but it must have published roots and be barred from re-entering Lisp
until the parent resumes.

### TLA+ model and runtime trace

Model the composed safepoint, mark/barrier, and fork protocols under FR-T04
and FR-T05 in `specs/tla/`. Use a finite heap with strong and weak edges,
a nursery and an old generation, at least two mutators and two workers,
one native transition, and competing collection and fork requests. Model
root and queue publication, allocation publication, strong-slot overwrite,
weak acquisition, card marking, overflow fallback, worker park and join,
fork success and failure, and parent and child recovery.

Check these safety properties:

- Every parked or native-safe mutator has a published snapshot for the
  handshake. Every scanned heap slot is initialized. The remembered set
  covers old-to-young edges when a minor collection consumes it.
- After a concurrent epoch closes, every reachable object in its reclaim
  set is marked. A lost barrier record requires a fresh stop-the-world mark.
  Relocation or reuse requires the worker scan phase to have ended.
- Fork requires a completed epoch, drained barrier and mark queues, and
  quiescent GC workers with no runtime locks held. A Lisp-continuing child
  requires a sole caller at the syscall and starts without parent
  registrations or waiters. A restricted child reaches `execve` or
  `_exit` without entering the runtime.
- Preparation rejection and syscall failure create no child. In the parent,
  worker and mutator admission opens only after the system call or rejection
  and restoration of a valid collector state.

Check liveness under fair scheduling, eventual safepoint polling or native
publication, and completion or rejection of the OS request. An enabled
collection can finish even when a fork request arrives during marking.
Every acquired fork gate eventually releases in the parent. A fresh
collection can finish in a Lisp-continuing child. Document these fairness
assumptions in the TLC configurations.

In a test build, record a run-local process and actor identifier, event
sequence, GC epoch or fork request ID, and logical object or card IDs where
the transition depends on them. Emit the events at publication or
linearization points. Capture root publication and park acknowledgements,
barrier enqueue or overflow, mark closure, reclamation, worker stop or join,
fork outcome, parent resumption, and the child's first permitted action.
For a restricted child, record the permitted action through a prearranged
native channel. Reject missing or overflowed traces as incomplete evidence.
Replay test traces against the TLA+ transition relation, with a shared fork
request ID relating the two process histories.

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

1. Land the L1-4 stop-the-world heap and L4-1 thread boundaries before M-1
   enables workers. Pass the FR-RS compile-fail, static assertion, and
   no-unwind checks at the affected interfaces.
2. Pass the TLC safety and liveness configurations and match real
   instrumented traces in serial, parallel, concurrent, and fork runs.
   Demonstrate counterexamples for a dropped deletion barrier and a fork
   before worker acknowledgement. Demonstrate that trace replay rejects
   those same faults in the implementation.
3. Run V5 checks for each supported collector mode with zero crashes or
   invariant violations. Exercise fork with idle and active marking, a
   competing collection, an extra Lisp thread, an unmanaged-thread
   configuration, and injected syscall failure. Verify deterministic rejection
   before the syscall in unsupported cases and a subsequent successful
   collection in the parent after each failure. On Linux and macOS run the
   three consumer compatibility cases, require parent and child collections
   after a Lisp-continuing fork, and check that the child cannot re-enter
   Lisp on the restricted path.
4. Publish the mode, heap limit, worker count, workload, target, toolchain,
   and commands with the raw measurements. Report pause distributions,
   longest individual pause, full-cycle time, fork preparation latency,
   throughput, and peak RSS against the serial collector at equal settings.
   Check the measured pauses against the M-1 target and the required
   24-hour soak against the existing V5 RSS cap.
