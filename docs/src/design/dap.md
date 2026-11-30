# Debug Adapter Protocol

FR-TL02 and FR-TL07 assign the source debugger to `ncl dap`. TL-6 delivers
breakpoints, stepping, and variable inspection. V10 tests the adapter and its
debuggee together over the public protocol. TL-6 follows L4-5 for
introspection and L3-12 for compiler diagnostics. The debugger operations
build on FR-O03. FR-M09 covers native stack inspection in perf and LLDB.

## Decisions

### Transport and session

`ncl dap` serves one local launch session over stdin and stdout. Each frame is
an ASCII `Content-Length: <bytes>` header, `\r\n\r\n`, and a UTF-8 JSON message.
<bytes> is the decimal body length in bytes. Use DAP request, response, and
event envelopes. Each sender starts its own `seq` at 1 and increments it by
1 for every message. Every response carries the corresponding `request_seq`.
The adapter sends its logs to stderr and reports debuggee stdout and stderr
as DAP `output` events with their corresponding categories.
[DAP base protocol](https://microsoft.github.io/debug-adapter-protocol/overview#base-protocol),
[DAP message schema](https://github.com/microsoft/debug-adapter-protocol/blob/main/debugAdapterProtocol.json).

Return `supportsConfigurationDoneRequest: true` from `initialize`. Optional
features are advertised only when implemented. The initial profile accepts
unconditional source breakpoints and read-only inspection. It rejects requests
for attach, evaluation, variable mutation, and reverse execution with
`success: false` and a human-readable message naming the unsupported request.
A `setExceptionBreakpoints` request with empty filters receives a successful
response. Requests for nonempty exception filters return an error.

`launch` starts a managed NCL child in source debug mode. Accept a required
`program` naming a readable Common Lisp source file, optional `args` as a list
of strings passed to the script, and optional `cwd` as the working directory.
The directory defaults to the program's parent. Accept `noDebug` absent or
false. Accept an optional `sourceRoot` to locate a checkout whose root differs
from the recorded layout. It defaults to `cwd`. Resolve launch paths in the
client's selected `pathFormat`. Require absolute native paths or absolute local
file URIs, respectively. Invalid fields, an unreadable program, and launch
failures return an unsuccessful `launch` response naming the field or cause.

Respond to `initialize` before sending events. After receiving a valid
`launch`, send `initialized` when ready to accept breakpoint configuration.
Accept `setBreakpoints` while the launch response is pending. Acknowledge
`configurationDone`, then send the successful `launch` response before
allowing the first Lisp form to execute. If launch validation fails or the
child exits before that response, send an unsuccessful `launch` response
with the cause, followed by `terminated`. After a successfully launched
child exits on its own, drain its output, send `exited` with its exit code,
and send `terminated`.

On `disconnect` or client EOF, terminate the launched debuggee and all of
its descendants, reap the adapter's child processes, and confirm that no
descendant is still running before the adapter exits. The cleanup mechanism
must retain control of all descendants after the debuggee exits or a
descendant changes its process group. A process group alone suffices only
if launch prevents descendants from leaving it. If `disconnect` arrives
while `launch` is pending, send the unsuccessful `launch` response with
`message: "cancelled"` before acknowledging `disconnect`. Send `terminated`
once if the client can still receive messages. Release session state and
close the transport.
[DAP launch sequencing](https://microsoft.github.io/debug-adapter-protocol/overview#launch-sequencing),
[DAP session end](https://microsoft.github.io/debug-adapter-protocol/overview#debug-session-end).

### Source identity and breakpoints

Map breakpoint and stack frame paths through the normalized relative path
recorded for a file and the session's `sourceRoot`. The runtime supplies
compiled source bytes or their digest for each file identity. Verify the
current source file at that path against this identity before publishing a
client location. Use the compiled snapshot or matching file bytes to convert
compiler byte offsets to UTF-16 columns. A path with mismatched bytes cannot
be reported as a source location, even when the adapter has a compiled
snapshot. Without matching bytes or a compiled identity, report the source
location as unavailable. Honor `linesStartAt1`
and `columnsStartAt1` in both directions. Both default to true. Use
client-native paths by default and percent-encoded local file URIs when
`pathFormat` is `uri`.
[DAP source and coordinate fields](https://github.com/microsoft/debug-adapter-protocol/blob/main/debugAdapterProtocol.json).

`setBreakpoints` replaces all breakpoints for one source and retires all of
its previous IDs. An empty list clears them. Return one entry per requested
location in input order with a fresh session-unique ID. If `sourceModified`
is true, mark each entry `verified: false` with `reason: "failed"`, including
entries for unloaded code. The message must ask the client to resubmit the
breakpoint against matching saved source. Reject conditional, hit-count, and
logpoint entries individually as unverified. Apply the remaining entries.

Choose the first stoppable form on the requested line at or after the
requested column, or the first on that line for a line-only breakpoint. A
verified entry reports the resolved source, line, and column. If the source
has yet to load, return `verified: false` with `reason: "pending"`. After
loading, missing or mismatched source bytes and lines without eligible forms
return `verified: false` with `reason: "failed"` and a message naming the cause.

When new code becomes executable, resolve pending breakpoints against its
source identity and install them before its first invocation. When a source
finishes loading with no eligible location, change the entry to failed.
A source that never loads leaves its entries pending until replacement or
session end. Send a `breakpoint` event with `reason: "changed"` and the same
ID if verification or the resolved position changes. Associate each location
with the code ID and offset so redefinition cannot retarget a breakpoint in a
live older frame. Retain bindings for matching live code until retirement.
Remove a retired range from breakpoint resolution and drop its bindings
before reusing its addresses. If the last live binding is removed, report
the breakpoint as unverified. A breakpoint hit sends `stopped` with
`reason: "breakpoint"` and `hitBreakpointIds`.
[DAP breakpoint configuration](https://microsoft.github.io/debug-adapter-protocol/overview#configuring-breakpoint-and-exception-behavior).

### Stepping and frame locations

The initial debug mode runs one managed Lisp thread. `threads` returns its
stable session ID and stopped events refer to that ID with `allThreadsStopped`
set to true. Stop before executing the selected source form. `stackTrace`
reports each managed frame's package-qualified Lisp name and source
location, with the innermost frame first. For a frame with an unavailable
source location, omit `source` and set `line` and `column` to zero.

The runtime supplies file and form IDs, package-qualified display names,
and unique code IDs for each definition and tier. It supplies source spans
in code-relative, half-open PC ranges after final layout. Range endpoints
fall on instruction boundaries. Compiler-generated instructions without
source carry a function and offset only. Look up an interrupted frame's
exact PC. For an unwound caller, bias its recovered return PC to the calling
instruction before looking up the range. Select records by the actual code
ID even when frames share a Lisp display name. Native call frame information
(CFI) supplies caller PCs across supported bridges. The runtime supplies
managed frame and binding information.

Stage matching source and binding maps with relocated code before publishing
its callable entry. Keep code and maps available until live frames and
metadata readers quiesce. Retire maps and breakpoint bindings before reuse
of the address. Expose L3-13 FASL records after normal validation and
publication. See [function and source identity](debug-info.md#function-and-source-identity),
[call frame information](debug-info.md#call-frame-information),
[JIT registration and retirement](debug-info.md#jit-registration-and-retirement),
and the [FASL debug records](fasl.md#debug-and-top-level-records).

For source-debug builds, tier-0 must preserve debuggable call boundaries,
stoppable source locations, and argument and local binding locations.
Keep these functions in tier-0 for the session. Runtime metadata identifies
the in-scope bindings at each stop and their recoverable locations. See
[optimized frames](debug-info.md#optimized-frames) for native frame
metadata. An optimized or foreign frame can have a display name and
location even when its bindings are unavailable.

`next` goes to the next executed source line in the same activation or in a
caller after that activation returns. `stepIn` enters the first debuggable
callee invoked on the current line and stops on its first executable line.
Without such a call, it behaves like `next`. `stepOut` runs until the first
stoppable source position reached after the current activation returns.
Default statement stepping uses source lines. A breakpoint encountered first
reports a breakpoint stop. With no further stoppable position before exit,
report session exit. `continue` resumes ordinary execution and returns
`allThreadsContinued: true`. The adapter sends the successful response to
any resume or step request before any resulting `stopped` event, including
a breakpoint stop.
[DAP execution requests](https://github.com/microsoft/debug-adapter-protocol/blob/main/debugAdapterProtocol.json).

### Scopes and variables

`scopes(frameId)` returns a `Locals` scope with a positive
`variablesReference` for a source-debug frame. `variables` with that
reference returns arguments and currently visible lexical bindings. The
innermost binding is shown when names shadow. Display integers in decimal,
strings with quotes and escapes, and symbols by name, including `NIL`.
Set `variablesReference` to zero for a scalar. A cons displays `#<CONS>`
with a positive `variablesReference` that returns `CAR` and `CDR` children
in that order. Reuse the reference for the same cons at the same stop and
expand one level per request so cycles remain inspectable. Display other
objects by their runtime type and inspect values without calling Lisp code.
A known binding with no recoverable value displays `<unavailable>` with
reference zero. A frame without binding metadata has no `Locals` scope.

Frame IDs and variable references are stable while stopped and are never
reused within the session. Keep object values rooted for inspection and
release those roots on resume or disconnect. Invalidate handles on
`continue`, stepping, and session end. A previous stop's handle must fail
even after a later stop. While the child is running, `stackTrace`, `scopes`,
and `variables` return `success: false` with `message: "notStopped"`. An
invalid or stale handle while stopped returns `success: false` and names
that handle.
[DAP object reference lifetime](https://microsoft.github.io/debug-adapter-protocol/overview#lifetime-of-objects-references).

## Rejected alternatives

- Scraping the interactive debugger loses frame and variable identity across
  stops and makes the adapter depend on terminal output.
- Using only DWARF and native unwind tables leaves managed bindings and
  language-level step targets unspecified.

SBCL 2.5.3 added a breakpoint stepper that needs no extra instrumentation.
Its manual limits breakpoints to known code locations and describes when a
local's value is unavailable.
[SBCL 2.5.3 notes](https://www.sbcl.org/all-news.html#2.5.3),
[Breakpoint Commands](https://www.sbcl.org/manual/#Breakpoint-Commands),
[Variable Value Availability](https://www.sbcl.org/manual/#Variable-Value-Availability).

## Open questions

- Choose how the adapter exchanges stop, resume, and inspection messages with
  its managed child, and how tier-0 records stoppable positions and locations.
- Specify optimized-local recovery and multi-thread stop coordination when a
  release requires support beyond source-debug builds.

## Handoff

Exercise V10 with a client that starts the real `ncl dap` process and sends
framed DAP messages to it. Use this fixture with one-based lines and columns.

```lisp
(defpackage #:dap-fixture (:use #:common-lisp)) (in-package #:dap-fixture)
(defun dap-inner (x)
  (let ((pair (cons x nil)))
    (car pair)))

(defun dap-outer (seed)
  (let ((first-result (dap-inner seed)))
    (+ first-result (dap-inner (+ seed 1)))))
(format t "ready~%")
(format t "~D~%" (dap-outer 7))
(format t "~D~%" (dap-outer 8))
```

1. Initialize and launch. While the launch response is pending, set a
   breakpoint on line 7. Assert that it is pending and that no program output
   or stop arrives before `configurationDone`. Require the configuration
   and launch responses, then a verified breakpoint event with the same ID
   at line 7 before the first `stopped` event. Match `hitBreakpointIds`, the
   thread ID, and the top frame `DAP-FIXTURE::DAP-OUTER` at line 7. Save its
   frame ID and the `Locals` scope's `variablesReference`. Read `SEED` as `7`.
2. Send `stepIn` and assert a step response then a stop in
   `DAP-FIXTURE::DAP-INNER` on line 3 above the outer frame. Send `next` and
   assert a stop on line 4. Read `X` as `7` and expand `PAIR` to `CAR = 7`
   and `CDR = NIL`. Repeat inspection and compare the handles. Require
   failure from `scopes` with the first stop's frame ID and from `variables`
   with its `Locals` scope reference.
3. Send `stepOut` and assert a step stop in the outer frame on line 8 with
   `FIRST-RESULT = 7`. Replace the breakpoint list with line 5 and assert
   an unverified response with a fresh ID. Clear the list with `[]` and
   continue. Require stdout events totaling `ready\n15\n17\n`, `exited` with
   exit code zero, and one `terminated`. The second outer invocation must
   complete without a stop.
4. In a separate launch, send `next` at the line 7 breakpoint and require
   a step stop in the outer frame on line 8. Set a new breakpoint on line 3.
   Send `next` and require the response before the stop at the new breakpoint.
   Send `setBreakpoints` with `sourceModified: true` while stopped and
   require an unverified result with an explanation. Disconnect and check
   that the debuggee exits.
5. Run a protocol case with zero-based coordinates and `pathFormat: "uri"`.
   Put `(progn "😀" (format t "ok~%"))` on the first line of `dap sample.lisp`.
   Set a breakpoint at line 0, column 12. Require the verified breakpoint
   and top frame to report the same coordinates and a URI ending in
   `dap%20sample.lisp`. Send an invalid launch path in a separate session and
   require an unsuccessful response with the path error and no debuggee output.
6. Disconnect after `initialized` in a launch awaiting configuration. Require
   an unsuccessful `launch` response with `message: "cancelled"`, the
   successful `disconnect` response, and one `terminated` event, in that
   order. Assert that the child has exited and emitted no program output.
7. Launch a fixture in which the debuggee starts a child that starts another
   child. Keep all three processes alive. Have the grandchild attempt to
   leave the process group. Record its new group or confirm the launch
   policy prevented the departure. Report `running` on stdout after the
   descendants signal readiness. Use the managed thread ID in `stackTrace`
   and require `success: false` with `message: "notStopped"`. Record the
   debuggee and both descendants from the local process table and assert
   they are alive before cleanup. In one run, send `disconnect`. In a second
   run, close the client's write end of the protocol connection. Require the
   adapter and all three recorded processes to exit. In the `disconnect`
   run also require the successful response and one `terminated` event.
   Repeat cleanup with the original debuggee already exited and both
   descendants still alive. Require the adapter and descendants to exit.
8. Launch a copy of the source fixture and stop at a verified breakpoint.
   Replace the actual file at the mapped path with different bytes while
   the debuggee is stopped. With `sourceModified` false, set a breakpoint
   for that source and require `verified: false` with `reason: "failed"`
   for the digest mismatch. Require `stackTrace` for the affected frame to
   omit `source` and return zero for both `line` and `column`.
9. Use two files with matching on-disk source and distinct locations for
   two definitions of the same Lisp function. While an invocation of the
   first definition is still on the stack, load the second definition and
   stop inside it on a nested call. Require `stackTrace` to show each
   activation at its own source location. Match the frame PCs and code
   IDs to the runtime trace and confirm the older frame retains its
   original ID. Resume until the older frame returns, drop the remaining
   references to the old body, and trigger code collection. Observe
   retirement in the runtime trace. Require a `breakpoint` change event
   marking the old location unverified and require a new breakpoint request
   for that location to remain unverified.
