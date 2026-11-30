# Language server

TL-5 implements FR-TL06 and the LSP portion of V10. The server provides
diagnostics, definition, completion, hover, macro expansion, and cross-references
over stdio. FR-M05 in plan rev1 requires hover to expose the Common Lisp lambda
list. L3-12 supplies compiler diagnostics (FR-E01 through FR-E04). L4-5 supplies
definition locations, lambda lists, and compiler-recorded cross-references
(FR-G07) for both LSP and Swank/Slynk (FR-G08).

## Decisions

### Transport and lifecycle

`ncl lsp` serves a single workspace over stdin and stdout using LSP 3.17 and
JSON-RPC 2.0. Each frame has ASCII headers, a required `Content-Length` giving
the UTF-8 body length in bytes, and `\r\n\r\n` before the body. Stdout carries
only protocol frames. The server writes logs to stderr.
[LSP 3.17 base protocol](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md#baseprotocol)

`initialize` selects the single `workspaceFolders` entry or falls back to
`rootUri` when `workspaceFolders` is absent or empty. With neither, the server
analyzes open documents only. Multiple roots or a non-file root fail
initialization with `InvalidParams` (`-32602`). The result advertises
`positionEncoding: "utf-16"`, `textDocumentSync: {openClose: true, change: 1}`,
`definitionProvider: true`, `completionProvider: {}`,
`hoverProvider: true`, `referencesProvider: true`, and
`experimental.ncl: {macroexpand: 1, xref: 1}`. The client sends `initialized`
before document traffic. A request before `initialize` receives
`ServerNotInitialized` (`-32002`). The server ignores early notifications
except `exit`. `shutdown` replies with `null`. Requests after `shutdown`
receive `InvalidRequest` (`-32600`). `exit` terminates with
status 0 after `shutdown` and status 1 otherwise.
[Initialize](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/general/initialize.md)
[Shutdown](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_includes/messages/3.17/shutdown.md)
[Exit](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_includes/messages/3.17/exit.md)

Each input frame allows up to 8 KiB of headers and 16 MiB of body. A missing,
duplicate, malformed, or oversized `Content-Length`, an oversized header, or
EOF within a frame ends the session with status 1. A complete frame with
malformed JSON receives `ParseError` (`-32700`) with a `null` ID and leaves
the session open. An unknown request receives `MethodNotFound` (`-32601`).
Response IDs preserve the request ID and its type. Notifications get no reply.

For `Content-Type`, an omitted charset defaults to UTF-8. Accept
`utf-8` and the legacy spelling `utf8`, case-insensitively. For another
charset, discard the complete frame using its byte count and send
`ParseError` with a `null` ID. The next frame can still be processed.

For a positive `initialize.processId`, monitor the named parent process
and exit when it dies. Use status 0 after `shutdown` and 1 otherwise.
A `null` process ID leaves lifetime under stdio and the exit protocol.
Reject a nonpositive process ID with `InvalidParams` (`-32602`).

### Source snapshots and trust

`didOpen` installs the supplied text and version and starts a new open
session for that URI. `didChange` with a strictly higher version replaces the
whole buffer. Older or duplicate changes leave the installed snapshot intact.
An open buffer takes precedence over its disk file. Queries use the workspace
view current when the server dispatches the request. Locations from a disk or
compiler index are valid only when their source content matches that view.

Before enqueuing `textDocument/publishDiagnostics`, check that the analysis
belongs to the current open session and installed version. Serialize the
check and enqueue with snapshot installation, and send queued frames in
order. Publish an empty array when an edit clears the last diagnostic.
`didClose` removes the overlay and enqueues a distinct empty notification.
Include the installed version, or the last installed version for a close,
only if the client advertises
`textDocument.publishDiagnostics.versionSupport`.
[LSP document synchronization](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md#textdocument_synchronization)

Document identities use file URIs. Convert half-open compiler byte spans to
zero-based lines and UTF-16 code-unit offsets using the same text snapshot.
Handle CRLF as a single line break. Clamp a character offset past a line's
end to the line length. An unsupported URI scheme, missing line, or offset
inside a surrogate pair in a request receives `InvalidParams`.
[LSP position](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/types/position.md)

The server uses package-qualified symbol identity, namespace, lexical binding
identity, and expansion origins from the reader and front end. The project
index includes open documents and sources from literal `DEFSYSTEM` forms.
With an [NCL manifest](lockfile.md), start discovery at its `asd` field.
Without one, start at `.asd` files within the workspace. In both cases,
read literal `:module`, `:file`, and `:pathname` entries as data and resolve
source paths inside the workspace. Skip components with computed
paths or definitions that require evaluation. This fallback lets TL-5 run
before TL-2. L3-12 supplies typed diagnostics and source locations. L4-5
supplies definition metadata and typed xref edges where their source matches.
Recoverable reader failures preserve the independently analyzable forms. When an expansion or binding
cannot be established, omit claims that depend on it. See
[Compiler pipeline](compiler-pipeline.md) lines 124–125 and
[HIR](hir.md) lines 85–98.

Automatic analysis uses a safe reader and static project metadata in every
session. It disables `#.` and project readtable hooks and never evaluates
project Lisp, loads `.asd` definitions, or fetches dependencies. An explicit
`ncl lsp --trust-workspace <path>` launch opts in to project macro execution
for that root for the life of the process. The path must match the initialized
workspace root after normalization and symlink resolution. A project file,
LSP initialization option, or macroexpand request cannot grant trust. Without
a matching root, expansion stays untrusted. An expansion request's file must
resolve inside the trusted root. C-3 owns the wider trust model.

### Standard methods

| Feature | Wire method | Required result |
| --- | --- | --- |
| Diagnostics | `textDocument/publishDiagnostics` | Push diagnostics for open documents. Each item carries source `ncl`, a stable code, severity, message, and a source range from L3-12 or the reader. See [Source snapshots and trust](#source-snapshots-and-trust) for publication, version, and clearing rules. |
| Definition | `textDocument/definition` | Return `Location[]` using source spans for resolved definitions or `null` when there is no source location. Return all source locations when a resolved identity has multiple recorded definitions. Return `null` when the symbol identity itself is ambiguous. |
| Completion | `textDocument/completion` | Return plain-text `CompletionItem[]`. Resolve visible lexical bindings and package symbols in the relevant namespace. For `pkg:prefix` offer only external symbols, and for `pkg::prefix` include internal symbols. Use a range edit preserving the package qualifier. Apply the ordering and deduplication rules below. Use `[]` when there are no candidates. |
| Hover | `textDocument/hover` | Return the symbol's qualified identity and kind, the lambda list for a known function or macro, and available source documentation. Render the contents as specified below and include the occurrence range. Return `null` when there is no resolved symbol. |
| References | `textDocument/references` | Return source occurrences of the resolved identity across the indexed workspace and open buffers. Honor `context.includeDeclaration`. Return `[]` for a resolved identity with no occurrences meeting the filter, and `null` for an unresolved or ambiguous identity. |

Sort references and definitions by URI and then range, and deduplicate
identical locations. Sort diagnostics by range, code, severity, and message.
Symbol identity keeps same-spelled forms in different packages, namespaces,
or lexical scopes distinct. Rank completion candidates by lexical scope
from innermost to outermost, then current package before other packages.
Within a rank, sort by label and qualified name. For identical replacement
text in the same namespace, keep the first candidate.

Render hover's first line as `QUALIFIED-SYMBOL (kind)`. When known, append
the lambda list on the next line in Common Lisp syntax. Append any docstring
on subsequent lines. Select the first supported kind from
`textDocument.hover.contentFormat` and default to `plaintext`. For `markdown`,
indent each rendered line with four spaces to display the same content as code.
[Push diagnostics](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/publishDiagnostics.md)
[Definition](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/definition.md)
[Completion](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/completion.md)
[Hover](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_specifications/lsp/3.17/language/hover.md)
[References](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/references.md)

### NCL requests

Clients discover the version of each extension in `capabilities.experimental.ncl`.
Each request includes a required integer `version` and the `textDocument` and
`position` fields from `TextDocumentPositionParams`. An unsupported version
or invalid fields return `InvalidParams`. Both methods accept an optional
integer `documentVersion` for an open buffer. When that value differs from the
installed version or the buffer has closed, return `RequestFailed` (`-32803`)
with `error.data.reason` equal to `stale-document`. If omitted, use the
installed snapshot when the request is dispatched.

`ncl/macroexpand` also requires `mode` with value `once` or `outermost`. At a
complete list's opening parenthesis or operator, select that list. At a symbol
macro, select the symbol. At any other position, select the innermost complete
list enclosing the position, or the atom there if it is outside any list.
Reconstruct the selected form's package and lexical macro environment from the
snapshot. In that environment, `once` applies `MACROEXPAND-1`
and `outermost` applies `MACROEXPAND`. The latter repeats outermost expansion
until the outer form stops expanding. Successful results have
`{range: Range, expansion: string, expanded: boolean}`. Print the expansion
as one readable form in the source package with pretty printing off. If a
complete form needs no expansion, print it with `expanded: false`. With no
complete form at the position, return `null`. An ambiguous or unavailable
expansion environment returns `RequestFailed` with reason
`unavailable-expansion`. A Lisp condition returns reason `expansion-failed`.
[Common Lisp HyperSpec macro expansion](https://www.lispworks.com/documentation/HyperSpec/Body/f_mexp_.htm)

Return `RequestFailed` with reason `untrusted-workspace` for an expansion
request outside the trusted root or in a default session. In a trusted
session, run explicit expansion in a worker process scoped to the requested
snapshot and discard it after the request. Keep worker output off protocol
stdout. Expanding arbitrary macros can execute project code with the user's
permissions. In normal use, the server limits each worker to five
seconds and 128 successive outermost expansions. Terminate and reap
the worker on timeout, and return `RequestFailed` with reason
`expansion-limit` on either limit. A failed request leaves the server
available.

`ncl/xref` requires `kind` with value `who-calls`, `who-references`, or
`who-macroexpands`. Resolve the symbol at the position in the function,
variable, or macro namespace, respectively. Return `Location[]` of the
corresponding recorded call sites, variable reference sites, or macro
invocation origins. Use the ordering and identity rules of standard
references. Return `[]` if the resolved identity has no matching edges and
`null` for an unresolved or ambiguous identity. FR-G07 defines these three
compiler-recorded relations.

## Rejected alternatives

- A Swank-only editor interface would require a Swank client and prevent
  standard LSP navigation and diagnostic delivery. SLIME's cross-reference
  operations establish useful Lisp relation names. CL-LSP reports standard
  definition, references, hover, and completion support.
  [SLIME xref commands](https://slime.common-lisp.dev/doc/html/Cross_002dreference.html)
  [CL-LSP feature status](https://github.com/cxxxr/cl-lsp#status)
- Full-tree expansion would blur the distinction between expanding an outer
  form and walking every nested form. SLIME exposes these as separate
  operations. A dedicated LSP request returns the expansion and its exact
  source range to clients that opt into the extension. rust-analyzer also
  documents a position-based expansion request.
  [SLIME macro-expansion commands](https://slime.common-lisp.dev/doc/html/Macro_002dexpansion.html)
  [rust-analyzer Expand Macro](https://rust-analyzer.github.io/book/contributing/lsp-extensions.html#expand-macro)
- Live-image analysis on every edit would make results depend on evaluation
  order and allow editor background requests to execute project code. A
  static snapshot gives navigation stable inputs and keeps execution behind
  the explicit trust option.

## Open questions

- Incremental text sync and indexing across multiple workspace roots can be
  evaluated after the full-sync contract passes V10.
- C-3 and TL-5 can share a workspace trust store after its ownership and
  revocation rules are settled. The process-local opt-in suffices for V10.

## TL-5 handoff

V10 runs the installed `ncl lsp` executable as a subprocess in a temporary
workspace. Send framed requests and notifications and compare decoded
messages against checked-in golden transcripts. Replace only the temporary
workspace URI prefix and, if emitted, `serverInfo.version`. Decode JSON
object fields without regard to key order and preserve array order, IDs,
coordinates, symbols, error codes, and error reasons. Check frame boundaries
and byte counts before comparison. Each transcript waits for the expected
reply or diagnostic before editing again, except for the stale-analysis
fixture below. Treat any extra stdout message outside the transcript's
allowed events as a failure.

- **Lifecycle and framing.** Assert the advertised capabilities, the error
  for a request before initialization, no reply to an early notification,
  and `MethodNotFound` for an unknown request. Split a valid frame across
  writes and send two frames in one write. Assert that `-32700` for malformed
  JSON leaves the next valid request usable. Start separate processes for
  duplicate and oversized `Content-Length` and partial-frame EOF. Each exits
  1. Assert `utf8` framing works and an unsupported charset returns
  `-32700` and leaves the next valid frame usable. Assert `shutdown`
  returns `null`, a subsequent request returns `InvalidRequest`, and
  `exit` yields 0. A standalone `exit` yields 1. Run with a monitored
  client parent and keep stdin open after the parent exits. Assert the
  server exits 1, or 0 in a separate run after it replies to `shutdown`.
  Assert that zero and negative process IDs fail initialization with
  `InvalidParams`.
- **Diagnostics and edits.** Assert code, severity, message, and exact span
  for a reader error and a compiler arity diagnostic. Use the stable code
  assigned to the arity case by L3-12 in the expected transcript. Fix the
  error in a newer unsaved version and assert `diagnostics: []` with the new
  version. Send a duplicate version and verify a subsequent query uses the
  installed text. Close an invalid buffer and assert the distinct empty
  notification with its last installed version.
- **Stale analysis.** With diagnostic version support enabled, pause the
  old analysis after it starts and before it can reach the publication
  check. Use a test-only synchronization point outside the wire protocol.
  In one run, install a higher version of the same open buffer and
  wait for its expected diagnostics. In a separate run, close the buffer,
  wait for its empty close notification, and reopen the same URI at the old
  version with different text. Wait for the reopened buffer's expected
  diagnostics, which must differ from the held analysis result. In each
  run, release the old analysis and verify it completes with its old
  result even if canceled. Wait until the server has handled the result
  and drained its outbound queue. Compare the complete transcript and
  require that the old analysis sent no diagnostic notification.
- **Definition and references.** Use two source files with same-spelled symbols
  in different packages and a shadowing local binding. Assert exact source
  spans and verify that `includeDeclaration` affects declaration membership
  alone. Move a target in an unsaved edit and assert the new span. Query an
  unresolved symbol and assert `null`.
- **Completion and hover.** Assert lexical shadowing, `pkg:` and `pkg::`
  visibility, exact replacement edits, and a source lambda list with an
  `&optional` parameter. Put a non-BMP character and an accented character
  before the query target on a CRLF line. Assert both the UTF-8 frame byte
  count and the UTF-16 output range.
- **Macro expansion and trust.** Use a `macrolet` where one outer macro
  expands into another and the result contains a nested macro. Compare
  distinct `once` and `outermost` results and exact source ranges. Assert
  `expanded: false` for a complete form with no expansion and `null` outside
  any form. Assert `stale-document` for an old buffer version and
  `expansion-limit` for a repeating expansion. Check a temporary side-effect
  marker stays absent after automatic analysis and an explicit expansion
  request in a default session. Assert `untrusted-workspace` for that
  request. A trusted session returns the expected expansion and can answer
  another query after a failed expansion.
- **Xref extension.** Query a function call, a same-spelled variable
  reference, and a macro invocation with their respective kinds. Assert
  exact original source locations and stable ordering. Verify that
  wrong-namespace and stale-index locations are absent. Run standard
  references with a client that ignores `experimental.ncl`.
