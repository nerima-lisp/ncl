# libncl C ABI

`libncl` defines the native C embedding boundary for FR-O01. O-1 owns its implementation and release artifacts after C-2 and L3-13. The host links a library, creates a Lisp session, and calls into the same runtime that drives the CLI.

The current Rust `Runtime` owns a `ThreadContext`, evaluator state, and an `Rc<ObjectRuntime>`. The CLI creates it with `Runtime::with_options` and calls `compile` or `load_file` (`packages/runtime/src/lib.rs` lines 45–106, `src/main.rs` lines 19–69). The C contract adapts these entry points. The existing [calling convention](calling-convention.md) governs generated code and runtime builtins. `ncl-ffi` owns Lisp-to-native foreign calls (`packages/ffi/src/funcall.rs` line 60).

## Decisions

### Release artifacts and negotiation

- Ship `ncl.h`, a shared library (`libncl.so` or `libncl.dylib`), a static archive (`libncl.a`), and target-specific link instructions. Cover x86-64 and AArch64 on Linux and macOS. Ship a core or other runtime data with the same release when the library requires it.
- Export one C bootstrap symbol, `ncl_get_api(major, minimum_minor)`. It returns an immutable library-owned function table or null if negotiation fails. It is callable before initialization and independent of the Lisp owner thread. Each table starts with `abi_major`, `abi_minor`, `struct_size`, and capability bits. The host reads a field only when `struct_size` includes the field and, for an optional operation, its capability bit is set.
- Within a major version, preserve the bootstrap signature, field offsets, signatures, status meanings, and ownership rules. Append entries for new minor versions. Use fixed-width integers for status codes, versions, flags, and handles, and `size_t` for in-process buffer lengths and counts. Options structs start with a size field and use documented defaults for absent trailing fields. Reject unknown required flags. The installed header and its companion tests freeze the layout on each target.
- Hide Rust and generated-code symbols from the shared library's public export set. Use the C ABI major for the shared library's compatibility identity. Version the C table independently of the compiler version and the [native FASL and code ABI](fasl.md). A host can negotiate its C table with a newer library while that library still rejects an incompatible FASL.
- Keep raw pointer validation and lifetime conversion in the existing `ncl-sys` unsafe boundary. Keep evaluation, handle ownership, and typed condition mapping in safe runtime code. The implementation must document how the exported shim reaches that code without a reverse dependency from `ncl-sys` to `ncl-runtime`.

### Lifecycle and host ownership

- Require the host to link or load a single copy of `libncl` per process. Each library instance enforces one active session. The host thread that creates the session owns all session calls and teardown. Return a typed busy status for a second create and a wrong-thread status before a foreign thread touches runtime state. Keep this ownership check independent of Lisp allocation and collection. Lisp-created threads use their own registered contexts and complete before teardown.
- Creation validates configuration and acquires resources before publishing a
  session handle. A failed create restores resources acquired during that
  attempt and leaves the owner slot idle.
- Destruction checks arguments and session identity in the ABI registry
  before accessing Lisp state. An invalid argument or handle returns the
  corresponding validation status. For a valid call, return `wrong-thread`
  from a different thread, `reentrant` from an owner-thread synchronous
  callback, then `busy` while a Lisp-created thread is active. Each rejection
  precedes teardown and preserves the session and handles. Successful
  destruction invalidates session, value, result, and diagnostic handles.
  A later create starts a fresh Lisp state, including on a different owner.
- The host supplies runtime paths and options explicitly or uses documented packaged defaults. The library does not parse host command-line arguments, change the working directory, enter a REPL, or expose a host process exit operation. Lisp code runs with the host process's privileges. Treat Lisp source, native FASLs, and callable foreign addresses as trusted input. A host that needs isolation must run Lisp in a separate process.
- On hardened macOS the host executable supplies the JIT entitlement when
  required by the [code-space](code-space.md) allocator. Report denial
  through a typed status.
- Keep the shared library loaded until process exit. Host code must coordinate process-wide operations with the owner. Raw host `fork` is outside the active-session contract. Any supported Lisp-initiated `fork` must use the [collector's fork protocol](gc-concurrent.md) and comply with its child restrictions. A v1 host uses its own process launcher or shuts down the Lisp session before raw `fork`.

### Embedded signals

Linking, loading, and ABI negotiation leave host signal state intact.
Embedded sessions use this policy in place of the [CLI signal policy](signals.md#signal-policy).
The host serializes process-wide changes and reserves any transferred
dispositions for the library until teardown.

| Signal | Embedded policy |
| --- | --- |
| `SIGSEGV`, `SIGBUS` | Creation requires consent to the guarded-stack facility. It may install NCL's fault dispositions and a suitable alternate stack on the owner and library-created threads. Consent includes fatal redelivery of faults outside recognized NCL guards. An existing non-default disposition, including one installed by the host runtime, is incompatible and causes creation to fail. |
| `SIGPIPE` | The host can opt in to `SIG_IGN` when its disposition is default or ignored. Without consent, preserve the host disposition. A write that cannot suppress `SIGPIPE` within this policy reports unavailable capability before attempting the write. |
| `SIGINT`, `SIGTERM`, `SIGCHLD`, `SIGPROF` | The host owns dispositions and delivery. The library leaves their mask bits intact on host threads and disables the CLI signal control thread and signal sampler. It never requests host termination or reaps host-owned children. |

Validate required consent and affected dispositions before the first
process or thread setting changes. Missing required consent or an
incompatible disposition returns unavailable capability with no session
published. Save the old actions, the owner's signal mask, and its
alternate stack registration before changing them. On later creation
failure or successful teardown, quiesce library threads and handlers,
restore every changed disposition and owner setting, then release the
library stack and owner slot. Preserve settings on other host threads.

If the session starts a child, it waits only for that recorded PID.
The host retains its own child statuses and leaves session-owned PIDs
for the session to wait on. Return unavailable capability before launch
if the host declares automatic reaping or `SIGCHLD` is ignored or has
`SA_NOCLDWAIT`. Follow the [fork admission rules](gc-concurrent.md#fork-handshake)
for any Lisp-initiated fork. The embedded signal ownership policy applies
through the handshake.

### Values, buffers, and execution

| Operation | Boundary contract |
| --- | --- |
| Evaluate or load | Evaluate length-delimited UTF-8 source. Load a source file or compatible native FASL using an explicit host path. Document the path encoding on each target. |
| Call | Resolve an existing named function by exact package and symbol names, independent of reader case conversion. Pass an ordered array of value handles. |
| Return values | Publish a result handle only after the call finishes and every value has a stable root. The result gives a count and indexed owned values in Lisp order, including zero values and `NIL` as distinct cases. Reads from an existing result never repeat evaluation. |
| Marshal scalar values | Construct and extract signed 64-bit integers and UTF-8 strings with checked conversion. Report a type mismatch, range failure, or invalid encoding as a typed status. |
| Retain and release | Give each owned reference its own handle. Releasing it drops only that reference. Copying a C handle number does not add ownership. |

Use opaque integer handles. Reserve zero as invalid. Validate each live handle's session, kind, and generation before resolving any Lisp reference. Prevent an issued handle from aliasing a later allocation after release, including after session recreation and after generation exhaustion. Reject stale handles, wrong kinds, and out-of-range indices as typed failures. The registry stores strong roots in slots the collector can update. Export no tagged `Word`, `ThreadContext`, stack address, or movable object pointer. Resolve each value through the existing [root protocol](gc-interface.md) under a branded Rust lifetime (FR-RS01). Publish live argument roots before a call that may allocate or reach a safepoint.

Borrow input buffers only for the call and copy retained content before returning. The host owns writable output buffers. For string and diagnostic copies, return the exact byte length without a terminator, support a null buffer with zero capacity for sizing, and leave short buffers unwritten. Validate lengths and pointer/length combinations before constructing Rust slices. The C caller supplies memory that remains live, aligned, accessible, and unaliased as required for the duration of the call. No allocator crosses the boundary.

### Failures and callbacks

Report success or a stable status category. Distinguish invalid arguments and handles, wrong thread, busy or reentrant entry, bad encoding, insufficient buffer, unavailable capability, load or initialization failure, resource exhaustion, and an unhandled Lisp condition. Initialize value and result outputs to the invalid handle after validating the output pointer. When available, an optional owned diagnostic handle provides a condition type and UTF-8 message for that call. Keep embedded Lisp condition objects rooted until release. The status is sufficient when no diagnostic can be allocated. Scripts can already have changed Lisp or host state before a later error is reported.

Reuse the [condition and non-local exit protocol](conditions.md). Handlers and Lisp cleanup execute on the Lisp side. A Lisp exit that would cross the host boundary becomes a control error, with pending state cleared before the next host call. Both C directions use non-unwinding `extern "C"` (FR-RS12). A callback returns a status to report failure. Its C++ adapter catches exceptions before returning, and host code cannot use `longjmp` across a library frame. The release profile uses `panic = "abort"` (`Cargo.toml` lines 133–138). An invariant violation that panics remains fatal. Recoverable failures follow ordinary result paths.

Owner-thread synchronous callbacks are a negotiated capability. If enabled, the host registers a C function pointer and user data in a session. A call publishes the suspended Lisp roots through the native transition, gives C borrowed argument handles valid until the callback returns, then resolves the returned Lisp value or translates a failure status on the Lisp side. The callback receives a result out parameter initialized to the invalid handle. On success it writes one owned value handle and transfers that reference to the runtime. On failure the runtime ignores the out parameter and every owned handle remains the host's responsibility. To return an argument or keep it beyond the callback, the host retains an owned handle first. Within the callback only the documented scalar conversion and retain/release operations may enter the library. Releasing a borrowed handle returns an invalid-handle status and leaves the borrowed value live until callback return. A nested eval, load, named call, or teardown returns a reentrant status with no session mutation. The host keeps the function pointer and user data live until unregister succeeds or the session ends. A Lisp reference retained past unregister cannot invoke released user data.

Direct calls into Lisp from arbitrary foreign threads and general-purpose `NCL-FFI` callback trampolines belong to FR-G03 and L4-2. A library lacking the synchronous callback capability leaves its bit clear.

## Rejected alternatives

- Export Rust `Runtime` or make the generated-code ABI public. Internal context offsets, tagged words, and code entry conventions evolve with GC and codegen.
- Return borrowed object pointers or loan a raw tagged word until the next call. An allocation or collection can relocate the referent before C returns to Lisp.
- Expose one implicit process-wide last error. Multiple operations and nested callbacks need independent diagnostic lifetime and ownership.
- Enter Lisp concurrently from every host thread or allow arbitrary reentrant calls. The evaluator's exclusive context and the collector's thread registration require an explicit reentry protocol.
- Use a C trampoline to catch or resume Rust panics, Lisp exits, or host exceptions across the boundary. This would bypass the runtime's cleanup and rooting protocol.

## Open questions

- Freeze the table layout, status numbers, diagnostic accessors, and linker metadata before releasing ABI v1.
- Determine the crate or shim layout that preserves the existing unsafe boundary and keeps private exports out of the linked shared library. Record ownership and dependency changes in the crate map when O-1 lands.
- Qualify packaged core selection and executable-memory ownership with the
  packaged C host. Qualify the minimum supported OS versions with that host
  before freezing them for ABI v1.
- Coordinate synchronous callback availability with L4-2. Record its capability status separately for each released artifact.

## Handoff

1. Compile a C11 smoke host against the installed header and link it against each release artifact on every supported native target. Use both a shared-library build and a static-library build. Inspect the built shared library's export list and major compatibility identity. The smoke host must run outside the source checkout using packaged runtime data. Record the runner, artifact identity, and result for Linux x86-64 and AArch64 and macOS x86-64 and arm64 (FR-D04). The macOS x86-64 artifact needs a packaging entry before qualification.
2. Assert current negotiation succeeds, an unavailable major or minimum minor returns null, and an older-header client can use the stable prefix of a newer table. Compare the installed header's field sizes and offsets with the shared and static builds on each target.
3. Create a session, evaluate and load a Lisp definition, invoke it by package and symbol, and assert its exact integer and UTF-8 results. Load a compatible FASL and reject an incompatible one before execution. Assert result counts for zero values, one `NIL`, and several values. Use undersized buffers and embedded zero bytes to verify byte-count and ownership rules.
4. Keep a returned heap object live through generated allocations and a moving GC under stress. Read its original contents through the handle afterward. Release and reallocate to verify that stale and wrong-kind handles fail. Destroy and recreate, including from a different owner thread, and verify that old session identifiers and handles fail.
   Submit the FR-RS01 compile-fail evidence and audit for zero public raw
   `Word` signatures outside the kernel adapter.
5. Drive wrong-thread entry, a second create, initialization failure after
   partial setup, condition signaling, and a Lisp non-local exit through the
   C host. Check cleanup, status and condition type, absence of host process
   exit, owned diagnostic lifetime, and a successful call afterward.
6. Test destruction with an invalid handle, a foreign thread during an
   owner callback, owner callback reentry with a live Lisp thread, and an
   owner call with an active Lisp thread outside a callback. Check each
   status in precedence order. Use the same session and a prior handle
   after each rejection, then destroy it after activity ends.
7. Check linking and negotiation, missing required consent, custom fault
   disposition rejection, optional `SIGPIPE` denial, successful teardown,
   and injected failure after each signal setup mutation. Compare prior
   actions, flags and masks, and owner and other-host-thread alternate
   stack state after each case. Use a host `SIGTERM` handler and one child
   owned by each side. Verify that each side can receive its own status
   and that the host handler remains active. With automatic reaping enabled,
   require unavailable capability before child creation. Verify that a Lisp-continuing
   fork with an unmanaged host thread rejects before the syscall and the
   session remains usable.
8. Where the callback bit is set, exercise a successful owner-thread
   callback, a returned error with no ownership transfer, borrowed-handle
   release and expiry, refusal of reentrant evaluation, and unregister
   while a Lisp reference remains. Check that GC during permitted callback
   operations preserves the outer call's live values. With the bit clear,
   require the core smoke host to run without a callback entry.
9. In a host with no other JIT provider, qualify
   [debugger discovery](debug-info.md#jit-registration-and-retirement)
   for shared and static release links. Launch and attach with LLDB, check
   a named Lisp frame, and observe code retirement. Check the shared
   library's dynamic export set for only `ncl_get_api`.
