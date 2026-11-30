# Project manifest and lockfile

D-31 and FR-TL03 assign TL-2 the project manifest, dependency lock, offline
build, vendoring, integrity verification, and export formats. L4-4 supplies
ASDF system loading. FR-TL09 assigns toolchain installation and selection to
TL-8 and refers to the FASL compatibility policy in FR-K02. This page defines
the interface between those lanes.

## Decisions

### Project manifest and dependency graph

A project root contains `ncl.project.json`, `ncl.lock`, and the project's ASDF
definition files. Starting from the working directory, the project CLI uses
the nearest ancestor containing `ncl.project.json`. Once it finds a manifest,
it reads the lock from that root. An invalid manifest is an error at that
root.

Both files are UTF-8 JSON objects without a BOM. Schema version 1 requires
every listed field and rejects unknown or duplicate keys, incorrect types,
invalid UTF-8 or surrogate escapes, and unsupported schema versions. Every
digest is 64 lowercase hexadecimal digits. A Git revision is a full
40-digit lowercase hexadecimal commit ID. [RFC 8259, Sections 4 and 8](https://www.rfc-editor.org/rfc/rfc8259.html#section-4).

| Manifest field | Type and meaning |
| --- | --- |
| `schema` | JSON number written as `1`. |
| `system` | Root ASDF system name. |
| `asd` | Relative path to the root system's `.asd` file. |
| `toolchain` | Exact NCL release string, `major.minor.patch` in schema 1. |
| `requires` | Array of direct dependency source IDs. |
| `sources` | Object keyed by source ID. Each value has `url`, `ref`, `systems`, and `requires`. |

Each source represents one Git repository. `url` is a credential-free
absolute HTTPS repository URL without a query or fragment. `ref` is a
full commit ID, a fully qualified `refs/heads/…` branch, or a fully
qualified `refs/tags/…` tag. A tag must resolve to a commit. Each
`systems` is a nonempty object mapping primary ASDF system names to
source-relative `.asd` paths. `requires` lists that source's direct
dependency source IDs. Schema 1 supports source IDs and primary system names
matching `[a-z][a-z0-9-]*` and requires each primary system's file basename
to be `<system>.asd`. ASDF can resolve a secondary system from its
registered primary definition using L4-4.

Paths use `/` separators and nonempty components. Reject absolute paths,
`.` and `..` components, backslashes, control characters, and version-control
metadata components. Validate containment without following symlinks. Reject
names that cannot be represented distinctly on the target filesystem.

The project declares all dependency sources and edges, including transitive
ones. The lock operation selects a single revision for each reachable source
ID. Reject duplicate edge IDs, repeated repository URLs under different IDs,
missing edges, cycles, unreachable declared sources, and duplicate primary
system providers, including the root system. Treat each source as a unit
when assigning its dependency edges. This lets existing repositories
participate without adding an NCL manifest to each one.

Build gives L4-4 the declared root file and verified system-to-file mappings.
Resolve ASDF dependencies only through these mappings and the running
toolchain's bundled systems. For a project or dependency system, reject an
ASDF cross-source dependency outside that source's declared edges. A missing
or undeclared system fails the build even when an inherited source registry
could supply it. The lock operation validates paths, revisions, and declared
graph structure without loading `.asd` files. ASDF evaluates system
definitions during the build, after verification.

### Lockfile

| Lock field | Type and meaning |
| --- | --- |
| `schema` | JSON number written as `1`. |
| `manifest_sha256` | SHA-256 of the exact manifest bytes, including whitespace. |
| `toolchain`, `system`, `asd`, `requires` | Values copied from the manifest. |
| `sources` | Object keyed by source ID. Each value copies `url`, `systems`, and `requires` and records `revision` and `tree_sha256`. |

Lock validation checks the manifest digest, copied fields, source IDs,
graph, and revisions before consulting local sources or the network.
Compare `requires` arrays as sets of unique source IDs. If a
manifest pins a full commit ID, the lock revision must match it. For a
branch or tag, its resolved commit in the lock governs builds until the next
explicit lock update. Even a manifest formatting change requires refreshing
the lock. A lock reader rejects unknown versions before loading or rewriting
the file.

The canonical writer sorts object keys and `requires` arrays by UTF-8 byte
order. It uses two-space indentation, LF, and a final LF. Every member of a
nonempty object and every element of a nonempty array starts on its own line.
Write one space after each colon and omit trailing commas. It emits decimal
integers and raw UTF-8 JSON strings, escaping quotes and backslashes and
encoding controls as lowercase `\u00xx` escapes. It emits empty arrays
and objects as `[]` and `{}`. It omits timestamps, machine paths, and local
cache state. Readers accept valid JSON with other whitespace, key order,
array order, or string escaping. Hash the canonical serialization of the
validated records to obtain `lock_sha256`. Commit both files.

This illustrative manifest declares a direct and a transitive dependency.

```json
{
  "schema": 1,
  "system": "sample-app",
  "asd": "sample-app.asd",
  "toolchain": "1.0.0",
  "requires": ["sample-parser"],
  "sources": {
    "sample-parser": {
      "url": "https://example.org/sample-parser.git",
      "ref": "refs/tags/v1.2.0",
      "systems": {"sample-parser": "sample-parser.asd"},
      "requires": ["sample-lexer"]
    },
    "sample-lexer": {
      "url": "https://example.org/sample-lexer.git",
      "ref": "refs/heads/main",
      "systems": {"sample-lexer": "sample-lexer.asd"},
      "requires": []
    }
  }
}
```

The corresponding `sources.sample-parser` lock entry would have this
shape. The URL, revision, and digest are illustrative.

```json
{
  "requires": ["sample-lexer"],
  "revision": "0123456789abcdef0123456789abcdef01234567",
  "systems": {"sample-parser": "sample-parser.asd"},
  "tree_sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "url": "https://example.org/sample-parser.git"
}
```

Cargo's manifest and lockfile provide a precedent for recording resolved
commits separately from declared dependency selectors. Cargo also
distinguishes vendoring, locking, and offline use. NCL defines its own graph
and digest formats under D-31. [Cargo manifest and lockfile](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html) · [Cargo vendor and manifest options](https://doc.rust-lang.org/cargo/commands/cargo-vendor.html#manifest-options).

### Source integrity and build modes

`tree_sha256` covers the exact source bytes and executable bits in a
commit. Read tracked blobs from the resolved Git commit without checkout
filters, line-ending conversion, or submodule traversal. Schema 1 accepts
regular Git files with modes `100644` and `100755`. Reject symbolic links,
submodules, and unsupported tree entries before writing a snapshot. Fetched
and local sources pass the same path and file-type checks. The verifier
rejects hard links, special files, additional files, and missing files.
Git metadata, empty directories, ownership, and modification times have no
encoding in the tree digest.

Hash this byte stream with the SHA-256 API identified in [Native FASL v1](fasl.md)
line 59:

1. The ASCII bytes `NCL-SOURCE-TREE-V1` followed by a zero byte.
2. The regular-file count as an unsigned 64-bit little-endian integer.
3. One record per file in ascending UTF-8 path byte order. Write the
   executable flag as one byte (`0` or `1`), path byte length as an unsigned
   32-bit little-endian integer, path bytes, file length as an unsigned
   64-bit little-endian integer, and file bytes.

Enforce bounds on input length, JSON depth, file count, path length, and
materialized bytes before allocating or writing beyond them. Copy
source bytes to a private staging directory using no-follow opens and
hash the bytes in that snapshot. Compile or export the verified snapshot
so a later change to a cache path cannot substitute other bytes. A hash
checks integrity against the committed lock. Updating the lock puts trust
in the selected source and revision.

| Operation | Behavior |
| --- | --- |
| Lock update | Resolve all selectors, fetch those commits, validate sources and paths, and compute their digests. Publish the complete lock by atomic replacement after the comparison below. |
| Build | Require a valid, current lock. Verify each tree, preferring the tree in the current vendor generation, then the local cache. If both are missing, fetch only the locked commit and verify it before use. A mismatch in an existing tree is an error. The build leaves the manifest, lock, and vendor data unchanged. |
| `ncl build --offline` | Apply the same checks with toolchain downloads and all dependency transport disabled. If a locked tree is unavailable in vendor and cache, report its ID and revision and exit nonzero before ASDF loads project code. |
| Vendor | Materialize the complete verified locked closure under `.ncl/vendor/<lock_sha256>/sha256/<tree_sha256>/`. A vendor operation may fetch missing locked commits unless invoked offline. Stage the closure beside its destination and rename it into place once. Reusing an already valid generation succeeds. An invalid existing generation is an error. A failed operation preserves earlier generations and the lock. |

An update records the manifest and lock bytes, including lock absence,
before resolution. Serialize the initial read and the final comparison
and publication among NCL lock writers with a per-project exclusive lock.
Release it during resolution. Under that lock, re-read both files and
compare their exact bytes with the recorded inputs immediately before
renaming the complete staged lock into place. If either differs, fail
and preserve both current files. Direct editors can still change the
manifest after the comparison. A subsequent build detects that change
through `manifest_sha256` and refuses the stale lock.

Vendor uses `lock_sha256` as its generation ID. Source cache entries are
keyed by tree digest and verified on every consumption.
Two concurrent commands cannot observe a partially published tree.
The offline flag governs NCL's dependency management and toolchain
selection. Project or dependency Lisp executed by ASDF runs with the
process's ordinary privileges. Exercise the full build with networking
disabled in the TL-2 fixture.

### FASL compatibility and toolchain selection

TL-8 uses the manifest's exact release pin to select an NCL executable.
The build checks the selected executable's reported release before starting
ASDF. An unavailable or mismatched pin produces an actionable failure.
An offline build requires an already installed matching toolchain.

D-36 treats FASLs and images as trusted code and requires ASDF cache keys
based on content hashes and cache permission checks. Partition generated
ASDF output and the project FASL cache by `lock_sha256`, including when
only a transitive macro provider changes. Only generated outputs within
this cache are eligible for reuse. Treat precompiled artifacts found in
project or vendored source trees as input files without cache authority.

Before reuse, check that the opened cache root, partition, intervening
directories, and candidate are owned by the effective user and lack group
or other write permission. Reject symlinks and require a regular,
single-link file for the artifact. Validate the opened entries and read
the same file checked. Report an unsafe cache directory before loading or
writing through it. Skip an unsafe candidate and compile into a fresh file
under a validated directory.

Compute the source SHA-256 from the selected source bytes that would be
compiled and require equality with the candidate's FASL source digest.
Retain the native cache key and run the FASL reader's format, target,
compiler identity, runtime ABI, policy, and feature checks before accepting
a hit. Rebuild from verified sources when these checks reject a candidate.
A direct Lisp `LOAD` of an incompatible FASL still signals the specified
condition. See [Native FASL v1](fasl.md) lines 55–59, 131–144, and 166–175
for metadata, validation order, and image compatibility under FR-K02.

### Export definitions

An export starts with a validated current lock and verifies every source
tree from vendor or the local cache. It fails if any required tree is
missing. Export is local-only and read-only with respect to the lock.
It emits the whole closure in deterministic order into a separate output
directory that does not yet exist. Generate files and any included source
snapshots in staging.
If the input cannot be represented in the consumer's syntax, identify the
tool and source ID and fail before publishing any output. The files are
derived from `ncl.lock` and carry only the guarantees listed here.

| Target | Output and mapping |
| --- | --- |
| Nix | Generate `ncl-deps.nix` and copy the verified sources to `vendor/<tree_sha256>/`. The Nix function takes `cl` and a Lisp package from the caller and returns an attrset of dependency derivations by source ID. For each source, `cl.lispDerivation` takes that vendored `src`, the declared names in `lispSystems`, the directories of its ASDF files in `lispAsdPath`, its commit ID as the derivation version, and the derivations for its direct edges in `lispDependencies`. The consuming flake owns its Lisp toolchain and Nix inputs. |
| ocicl | Generate `ocicl.csv` with one row per primary system. Use `<system>,git+<url>@<revision>,<repo-basename>-<first-seven-revision-digits>/<asd>`. Remove a final `.git` from the repository basename. Reject ambiguous basename-plus-short-revision directories or fields that contain commas, newlines, or ocicl origin delimiters that cannot be represented. The consumer may re-fetch the pinned commits. |
| Qlot | Generate `qlfile` containing one `local <source-id> vendor/<tree_sha256>` declaration per entry, with a copy of each verified source. The `local` entries place vendored source trees on the ASDF registry. Use a fresh export directory so a prior `qlfile.lock` cannot override the new definitions. Qlot's own installation can still need its bootstrap inputs. |

The Nix exporter accepts a dependency's root-level `.asd` file or a nested
one whose directory components each match `[A-Za-z0-9._+-]+` and satisfy the
path rules above. Root-level files need no `lispAsdPath` entry. Pass nested
directories as slash-separated strings relative to the source root.
cl-nix-forge inserts each directory into a shell assignment for the
colon-separated `CL_SOURCE_REGISTRY`. Reject an unsupported directory before
publishing, with a diagnostic that names Nix, the source ID, and the offending
path. Other export targets use their own path rules.
[cl-nix-forge registry construction](https://github.com/nerima-lisp/cl-nix-forge/blob/main/lib/core/asdf-derivation.nix#L274-L281).

The Nix projection targets the documented cl-nix-forge derivation API.
Nix fixed-output fetcher hashes describe Nix outputs. NCL's tree digest
uses the byte stream above to address the copied snapshots.
[cl-nix-forge building systems](https://github.com/nerima-lisp/cl-nix-forge/blob/main/docs/src/reference/building.md#lispderivation) · [Nixpkgs fetchers](https://nixos.org/manual/nixpkgs/stable/#sec-pkgs-fetchers).

ocicl's Git rows use a full commit ID and place the checkout under a path
relative to `ocicl/`. For registry sources, its CSV instead carries an OCI
artifact digest, which the schema 1 exporter cannot derive from a source
tree. NCL verifies its own digest before export. The ocicl projection
delegates subsequent fetching to ocicl. [ocicl Git installation](https://github.com/ocicl/ocicl#installing-systems-from-git) · [ocicl Git row layout](https://github.com/ocicl/ocicl/blob/main/src/git.lisp#L190-L239).

Qlot supports pinned Git refs as well as project-relative local paths. A
local source retains the verified copy and lets NCL emit a `qlfile` without
depending on Qlot's lock serialization. Qlot may generate its own lock when
consuming the output. [Qlot local source](https://github.com/fukamachi/qlot#local) · [Qlot relative path resolution](https://github.com/fukamachi/qlot/blob/master/src/source/local.lisp#L19-L50) · [Qlot install](https://github.com/fukamachi/qlot#install).

## Rejected alternatives

- Use a foreign lockfile as the project lock. Each format describes its
  own resolver inputs and integrity checks. Combining them would give
  different answers about which bytes NCL may build.
- Infer the full graph by evaluating ASDF definitions at lock time. This
  executes dependency code before the selected sources are verified and
  lets the current Lisp environment affect lock creation.
- Pin only a Git revision or hash a downloaded archive. The build reads a
  materialized tree and needs to detect changes to its inputs. Archive
  compression and metadata can change while those inputs stay the same.
- Store FASL compatibility limits in each source entry. The runtime
  compares native artifact metadata with the active compiler and target.
  Duplicating these fields in the project lock would create conflicting
  compatibility rules.

## Open questions

- TL-1 assigns CLI spellings for lock update, vendor, and export, and
  integrates these errors into the common diagnostics contract.
- TL-8 defines how an exact release selects a target-specific installation.
  The FASL reader continues to decide artifact compatibility.
- Later schema versions can add immutable OCI and archive sources,
  path dependencies, or dependency discovery. Adding any of these needs
  an explicit integrity and export mapping.

## Handoff to TL-2

Use a project that loads a direct dependency which itself loads a
transitive dependency. Make the transitive source provide a macro whose
value the root system reports, so selecting the wrong source or a stale
FASL fails the assertions. Use pinned local HTTPS Git fixtures or an
injected transport with assertions about exact request arguments.

1. Lock the project twice with the same inputs and compare full file bytes.
   Move the transitive ref and show that a build uses the prior revision
   and value. Run the explicit update and assert the new revision, tree
   digest, runtime value, and changed ASDF cache partition. Inject failure
   on the second source and confirm the previous lock bytes survive.
   Pause an update after reading its inputs. In one run write a different
   valid manifest and leave the old lock in place. In a second run leave
   the manifest unchanged and publish a different valid lock through a
   concurrent update. Resume the paused update in each run. It must exit
   nonzero and preserve the exact manifest and lock bytes present at resume.
2. Vendor the closure and build with an empty source cache, disabled
   network, and a preinstalled toolchain. Assert the expected runtime
   value, zero transport calls, and unchanged lock bytes. Repeat with a
   complete cache and no vendor directory. Remove a required tree from
   both vendor and cache and assert a nonzero exit with its source ID,
   zero fetch calls, and no Lisp evaluation. Reformat a valid lock and
   assert reuse of the same vendor generation and cache partition. After a
   lock update, fail vendoring partway through staging the new generation.
   Assert that no new generation directory is visible, the prior generation
   is byte-for-byte intact, and the new lock bytes are unchanged.
3. Compare an independently generated golden tree digest, including an
   executable file and nested file path. Change a source byte or executable
   bit, add a file, and substitute a symlink. Each case must fail
   verification before any project code runs. Feed invalid JSON, an
   unknown schema, a stale manifest, a path escape, a dangling edge, a
   cycle, and duplicate providers. Assert a nonzero exit that identifies
   the failing input and preserves the previous valid state.
4. Test a mismatched toolchain release, then assert rejection before ASDF.
   Supply a cache entry from a different compiler or policy and one whose
   source digest differs from the selected source. Assert that each rebuilds
   from the selected source. Repeat with a group-writable entry and with a
   compatible FASL present only in a vendored source tree. Assert no hit
   and the expected value from source in each case. With an other-writable
   cache partition, assert refusal before any FASL load or cache write.
   Exercise direct `LOAD` separately through the FR-K02 compatibility tests.
5. Export twice and compare emitted definitions and source bytes. With
   pinned consumer versions, build the Nix fixture from the generated
   derivations, install the ocicl fixture from the CSV, and load the Qlot
   fixture with `qlot exec` after Qlot setup and installation. Assert the
   transitive macro value in all three consumer environments with empty
   inherited ASDF registries. Use a root-level dependency definition and a
   transitive definition in a nested directory such as `src-v1/core_lib+v2.0`.
   For Nix, also assert that `lispAsdPath` contains the relative nested directory
   and needs no entry for the source root. Move the upstream ref and repeat
   from clean consumer state. Test that an unrepresentable ocicl path or a
   source missing from both local stores fails without publishing an output
   directory, refreshing the lock, or calling the dependency transport.
6. Keep verified sources in local storage and use otherwise valid lock
   entries whose declared `.asd` directories contain `:`, `$`, and `"`,
   in separate fixtures. For each, export to a fresh Nix destination and
   assert a nonzero exit naming Nix, the source ID, and the offending path.
   Assert that no destination was published and that the lock bytes and
   any prior export's files and bytes are unchanged. Repeat with a prior
   export as the destination and assert refusal and the same preservation.
   Assert zero dependency transport calls in each run.
