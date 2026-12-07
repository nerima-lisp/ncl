# Wave plan

The [roadmap](roadmap.md) describes the order of work for NCL 1.0. [Project decisions](decisions.md) records the decisions and their sources. This page defines the release criteria, requirements, verification, and lane dependencies. Entries describe planned work unless they identify an observed result.

The 2026-11-07 specification and the 2026-11-29 plan revisions and fact check are internal project records held outside this repository. This page records the resulting 1.0 rules. The 2026-11-29 decisions take precedence where they update the earlier requirements, verification layers, or L0–L5 lanes.

## Project acceptance criteria

All criteria apply to the same 1.0 release candidate. Compare with the latest released SBCL on the same day, on the same machine for timing comparisons, and record its exact version, target, and policy. Use x86-64 and AArch64 on Linux and macOS. Windows stays outside the 1.0 target matrix.

| ID | Pass condition | Evidence |
|---|---|---|
| AC-1 | NCL's ANSI pass set includes every passing SBCL test across all four targets under `safety-3` and `speed-3-safety-1`. | V1 |
| AC-2 | The ansi-test random tester has zero mismatches for a fixed seed count. L0-4 sets that count. | V2 |
| AC-3 | The 64 cl-bench cases have a geometric mean at most SBCL's, with each case at most 1.5 times SBCL's time. | V7 |
| AC-4 | NCL compiles the fixed corpus at least as fast as SBCL. Loading a FASL does not recompile it. | V8 |
| AC-5 | Startup time and distribution size are at most SBCL's, with matching startup options. | V8 |
| AC-6 | Every SBCL-passing test in the fixed Quicklisp top-100 set passes in NCL. SLIME/SLY, LSP, and DAP end-to-end tests pass. | V9, V10 |
| AC-7 | GC stress, sanitizers, and fuzzing report zero crashes. All nightly jobs pass. A 24-hour soak stays within the RSS budget. | V5, V6, V12a |
| AC-8 | The [retained FR-A–FR-K requirements](retained-requirements.md#language-compiler-and-runtime-requirements), including Unicode 18 support, and the FR-M features required by D-18 meet their acceptance conditions. | Feature tests |
| AC-9 | The FR-J and FR-RS Rust quality checks pass. | Lints, scripts, compile-fail tests |
| AC-10 | Test classification reports zero example-only tests. TLC, implementation trace checks, and every seeded mutation check pass. | V0, V4, V14 |
| AC-11 | The FR-S security requirements pass. | V6, documentation, CI |
| AC-12 | The FR-Q design requirements pass. | Architecture checks |
| AC-13 | SB-* public APIs and contrib behavior match the SBCL-passing tests, subject to documented internal-only exclusions. | V15 |
| AC-14 | Every repository in the fixed nerima-lisp manifest passes `nix flake check` under both SBCL and NCL on `x86_64-linux` and `aarch64-darwin`. Dogfooding completes with zero NCL-caused regressions. | V9n |
| AC-15 | The CLI, project tooling, diagnostics, editor and debugger integrations meet FR-TL. | V10, CLI tests |
| AC-16 | The public release claims, distribution, and support evidence meet FR-V. | V11, audit records |

D-34 excludes `WALK-LIST/MESS` and requires per-iteration normalization for cases under 3 ms. Collect passing ANSI test names, benchmark times, startup measurements, and distribution sizes for the candidate's same-day baseline. Fixed counts and timings from earlier baselines are historical measurements. The scheduled or manually dispatched scoreboard can provide evidence for comparison. Its job status is optional for the tag decision.

The commands are in the repository's `docs/release.md` under **Measure compatibility and performance**. Both runners currently pin SBCL 2.6.10. C-5 updates the pins if they differ from the latest release at evaluation time.

Landing uses the changed-path coverage gate. Tagging also requires at least 95% workspace regions coverage under D-21. The 24-hour soak and the dogfooding period precede 1.0. The production-workload canary follows it.

## Functional requirements

### Language, runtime, and compiler

The [retained requirements](retained-requirements.md#language-compiler-and-runtime-requirements) give the scope and acceptance conditions for each FR-A–FR-K ID.

| Group | Retained scope |
|---|---|
| FR-A | Signal typed CL conditions from compiled code, recover from stack and heap exhaustion, complete FORMAT and the reader, report harness outcomes, handle runtime signals, and manage executable code pages safely. |
| FR-B | Track all 978 COMMON-LISP external symbols by ANSI chapter, including compiler and environment semantics, types, sequences, LOOP, CLOS, structures, conditions, packages, numbers, strings, arrays, pathnames, streams, printer, and I/O. FR-B10 requires Unicode 18. |
| FR-C | Ship the HIR contract and the required optimization passes. Keep IR checks and generated-code assertions for code quality. |
| FR-D | Match native behavior across the four targets. Cover instruction selection, register allocation, GC maps, versioned native FASLs, saved images, disassembly, and JIT debug data. |
| FR-E | Provide source-located warnings and notes, correct `COMPILE` and `COMPILE-FILE` status values, and efficiency notes at `(speed 3)`. |
| FR-F | Provide the generational heap, Lisp GC API, threads and synchronization, external formats, hash-table extensions, startup, shutdown, and evaluation. FR-M01 adds parallel and concurrent marking. |
| FR-G | Cover Gray streams, AMOP, FFI, OS and sockets, upstream ASDF/UIOP, Quicklisp/ocicl/qlot, introspection, Swank/Slynk, and contribs. FR-G10 requires proposing `#+ncl` backends upstream for ASDF, CFFI, bordeaux-threads, and trivial-features, with separate approval for each upstream PR. |
| FR-H | Provide interactive and low-level debugging, REPL, profiler, and coverage. O03 makes breakpoints and stepping required. |
| FR-I | Measure per-pass time and memory, compile-file throughput on a fixed corpus, and tier-0 latency for interactive compilation. |
| FR-J | Enforce typed errors, package by feature, crate-dependency rules, hot-path costs, lint ratchets, safety documentation, and the full target matrix. |
| FR-K | Mechanically enforce release gates across all four CI targets. Ship debug symbols, provenance, an SBOM and reproducibility evidence. Sign and notarize macOS artifacts with the allow-jit entitlement. Document the Linux glibc floor or link statically with musl. Verify FASL and image versions, security and crash checks, and publish user and operator documentation. |

For FR-B18, [CLHS 1.5.1.2](https://www.lispworks.com/documentation/lw51/CLHS/Body/01_eab.htm) requires documentation of every implementation-defined item. Documenting implementation-dependent behavior is encouraged.

### SBCL compatibility (FR-X)

| ID | Requirement |
|---|---|
| X01 | Run SBCL's `tests/` and each contrib suite on both implementations. Record any test excluded because it depends on SBCL internals, with its reason. |
| X02 | Record a behavior test or a reason for non-support against each section of the SBCL manual. |
| X03 | Map and test SBCL-style startup options, including `--noinform`, `--no-sysinit`, `--no-userinit`, `--core`, `--quit`, `--end-runtime-options`, `--end-toplevel-options`, `--tls-limit`, `--merge-core-pages`, `--disable-ldb`, `--lose-on-corruption`, `--dynamic-space-size`, and `--control-stack-size`. Match `*runtime-pathname*`, `*core-pathname*`, and `*posix-argv*`. |
| X04 | Mark a symbol implemented only when its ANSI tests all pass. |
| X05 | Assign a crate and lane to every in-scope contrib, including sb-gmp, sb-mpfr, sb-capstone, sb-aclrepl, sb-grovel, sb-rt, sb-perf, sb-simple-streams, and sb-manual. |
| X06 | Accept `*evaluator-mode*` with `:interpret` and use tier 0 to evaluate. |
| X07 | Require extensible sequences if the Quicklisp top-100 scan finds usage. |

W-D9 defines the initial SB-* public packages, contribs, and 58 library-referenced internal symbols. The SB-* compatibility packages share symbol objects with NCL packages where behavior matches. The owning domain crate implements SBCL-only names. D-15 sets `:ncl` in `*features*` as the 1.0 goal so libraries can select an NCL backend with `#+ncl`. N7-D05 selects the upstream `asdf.lisp` distribution. FR-Q requires removing the existing `ncl-asdf` and `ncl-uiop` stub crates from the workspace.

Scope contribs using the current per-platform SBCL baseline. SBCL 2.6.7 added ARM64 SB-SIMD support, so FR-M04 includes SB-SIMD-ARM64 and NEON on macOS arm64. The historical extraction's exclusions apply to that recorded baseline.

### nerima-lisp migration (FR-N)

| ID | Requirement |
|---|---|
| N01 | Freeze a manifest of all in-scope Common Lisp repositories. Exclude Rust's `paredit-cli` and `cachix`. Limit `.github` changes to organization policies. |
| N02, N02a | Map 151 internal symbols to public NCL APIs. The inventory includes 143 additional symbols and eight of the original 58 that manifest repositories use. Include the SBCL public APIs used by these repositories in the mapping. Design replacements for missing behavior, including coverage, frame inspection, terminal and process handling, signals, Unicode, numeric types and traps, memory mapping, disassembly, image options, and grovel. |
| N03 | Move implementation-specific code into `cl-host-kit` with a passing SBCL backend first. Add its NCL backend when the required public APIs exist. |
| N04 | Update `CODING_STANDARD.md` and `DEPENDENCY_POLICY.md` for both implementations. |
| N05 | Add NCL to `cl-nix-forge` in `lispImplementations`, the app.nix `dynamicSpaceSize` assertion, and `coverage.nix`. Package NCL and an equivalent of `nclPackages`. Build nixpkgs Lisp packages such as alexandria, cffi, and usocket with NCL. |
| N06–N08 | Add `#+ncl` support across the manifest, preserve passing checks on both implementations, and switch the organization's CI default to NCL for dogfooding. |

The nix route uses nixpkgs Lisp packages sourced from Quicklisp through `cl-nix-forge`. The organization builds use this route without the Quicklisp client. The November dependency inventory counted 65 repositories depending on `cl-weave`, excluding the organization template. AC-14 applies to the repositories in the frozen organization manifest. D-23 requires tests, coverage checks, and `program-op` executables on x86_64-linux and aarch64-darwin.

### Compiler and runtime features (FR-M)

| ID | Requirement | Acceptance |
|---|---|---|
| FR-M01 | Generational GC supports parallel and concurrent marking with SMP mutators. Specify how collectors stop and resume for `sb-posix:fork`. | Pause budget set from L0-3 measurements, TLC and trace tests for barriers and fork, V5. |
| FR-M02 | Native tier 0 collects type feedback and inline-cache data. Tier 1 speculates, restores frames and returns to tier 0 when a guard fails, and enters through OSR for long loops. FASL carries tier-0 code and reoptimization data. | Test deoptimization for every speculation, require zero tier mismatches in V13, and demonstrate a cl-bench improvement. Bytecode is conditional on tier 0 missing the latency budget. |
| FR-M03 | Apply e-graph equality saturation. C-2 chooses its compiler stage. | IR round trips, exhaustive equivalence at small bit widths, detection of a seeded unsound rule, and no cl-bench geometric-mean regression. |
| FR-M04 | Provide the SB-SIMD API, including SB-SIMD-ARM64, with AVX2 and NEON. Auto-vectorization is optional. | Compare passing SB-SIMD tests with SBCL. |
| FR-M05–FR-M07 | Provide LSP, JSON and SARIF diagnostics, and an ASDF-backed project CLI that works with existing registries. | V10, SARIF 2.1.0 validation, and a create-to-test CLI round trip. |
| FR-M08 | Add a WASM target and WASI and browser runtimes. C-2 compares WasmGC with a collector in linear memory before M-8. | Native and Wasmtime ANSI pass sets agree for supported features. Document platform exclusions for threads, FFI, and `run-program`. Run cl-bench on Wasmtime. |
| FR-M09 | Emit DWARF and unwind information and expose named Lisp frames in `perf record -g` and `lldb bt`. | Debug evidence on release artifacts. Lane assignment is pending. |

### Product tooling (FR-TL)

| ID | Requirement |
|---|---|
| TL01–TL02 | Provide help, a manual page, completions, SBCL-compatible options, and the `new`, `build`, `test`, `run`, `fmt`, `lint`, `doc`, `bench`, `lsp`, `dap`, `doctor`, and `self update` commands. |
| TL03 | Provide a project manifest and revision/content-hash lockfile. Support offline builds, vendoring, validation, and nix, ocicl, and qlot output. |
| TL04 | Run cl-weave first and provide FiveAM, Parachute, Rove, and lisp-unit2 adapters. Support filtering, parallel jobs, timeouts, and JUnit, TAP, and JSON reports. |
| TL05 | Provide an idempotent formatter and a linter with suppressions. |
| TL06–TL07 | Provide LSP diagnostics, definition, completion, hover, macroexpand, and xref. Provide DAP breakpoints, step, and variable inspection. |
| TL08 | Include error codes and source excerpts, with JSON and SARIF output. |
| TL09–TL10 | Provide an installer, per-project toolchain pins, FASL version validation, and precedence rules for `NCL_HOME`, core paths, and XDG settings. |
| TL11–TL13 | Provide REPL completion, searchable history, bracketed paste, `NO_COLOR`, and non-terminal behavior. Include documentation and benchmark generation, CI templates, diagnostics and detailed versions. Document the absence of telemetry. |

### Features adopted from other implementations (FR-O)

| ID | Requirement |
|---|---|
| O01 | Tree shaking, shared and static `libncl` artifacts, a C embedding API, FASL bundling, and image compression. |
| O02 | Advice and wrappers for undefined and generic functions, watchpoints, deoptimization, and reoptimization. |
| O03 | Breakpoints, stepping, trace options, frame returns and restarts, and `*save-source-locations*`. SBCL 2.5.3 added breakpoint commands and a breakpoint-based stepper that requires no extra instrumentation. |
| O04 | LCOV output, time/space/call-count profiling, `disassemble :profile`, merged coverage, `search-roots`, and LLDB/perf integration. |
| O05 | Diagnostic filters, warning limits, a note type hierarchy, and compiler policy restriction and description. |
| O06 | Package-local nicknames, `*on-package-variance*`, `freeze-type`, and `truly-the`. |
| O07 | Source-tracking reader and CST, docstring extraction, and an `ed` hook. |
| O08 | Cross-compile user code. |
| O09 | Generate FFI bindings from headers with an interface database and grovel using the system C compiler. |
| O10 | Queues, mailboxes, gates, frlocks, rwlocks, and thread pools. |
| O11 | Full SB-UNICODE API and a restart to disable floating-point traps. |
| O12 | Map a file as a Lisp vector. |

C++ and Objective-C interop, GUI and IDE features beyond LSP and DAP integrations, mobile, bundled libraries, and other targets are post-1.0 candidates. The LSP and DAP integrations in TL06–TL07 are required for 1.0.

### Rust and design (FR-RS, FR-Q)

| ID | Requirement |
|---|---|
| RS01–RS02 | Give GC handles branded lifetimes and HIR pass inputs typestates. Use compile-fail tests on public items to reject unrooted values across safepoints and lowering of unverified HIR. |
| RS03–RS04 | Use `non_exhaustive` for stable public APIs, with closed IR and condition enums. Check Send and Sync statically and separate collector and mutator types. |
| RS05–RS06 | Use `#[must_use]` RAII guards for safepoints, bindings and interrupts. Assert that `ThreadLayout` offsets match the codegen ABI at compile time. |
| RS07–RS09 | Build files in parallel with `std::thread::scope` and require byte-identical output. Generate builtin registration, ownership, and typed error mappings with a std-only proc macro. Preserve the error source chain through the CL condition. |
| RS10–RS12 | Use `core::arch` in `ncl-sys` for runtime SIMD and measure mark bitmap, UTF-8, and hash paths. Enable Clippy's `undocumented_unsafe_blocks` explicitly and enforce `unsafe_op_in_unsafe_fn`. Mark heap allocations and guards `#[must_use]`. The `extern "C"` boundary must prevent unwinding. |

Use stable Rust for builds and pin nightly by date for Miri and sanitizer jobs. Update the stable pin quarterly. Use [CLHS vocabulary and crate boundaries](../design/coding-standards.md) in the context map, glossary, aggregate invariants, and docs for each public crate API. Record ADRs and check the [crate dependency graph](../design/crates.md), feature module names, and typed public crossings between contexts. Require zero stubs, empty function cells, TODOs, and reachable `Unsupported` paths for 1.0.

### Tests, performance, and security (FR-T, FR-P, FR-S)

- Classify tests as properties, state-machine comparisons, or fixed-seed regression cases found by a property. Record generators and invariants per crate and ratchet the parent count of example-only tests down to zero. Leave external suites in their original format.
- Limit proptest and its pinned transitive dependencies to development. Check `cargo tree -e normal` for zero third-party runtime crates and audit the permitted development dependency tree.
- Put TLA+ specifications under `specs/tla/` and check safety, liveness, and fairness in TLC. Model safepoints and stop-the-world handshakes, heap/TLAB, marking/barriers and fork, thread state and synchronization, signals and guards, interrupts, deopt/OSR, and code publication. Require a passing TLC model before the corresponding implementation lands (FR-T06). Fail the gate if a protocol changes without a corresponding specification update. For FR-T05, log implementation events in test builds and check that the TLA+ specification permits each trace. A deliberate implementation defect must make the trace check fail.
- Inject documented mutations into GC, register allocation, type inference, and the reader. Verify that nightly checks detect every mutation and report mutation scores for critical crates. Exercise deliberately bad e-graph rules and empty verification inputs as well.
- Run the lightweight V7 performance comparison for each candidate. Use at least five interleaved A/B repetitions. A regression has both the median and minimum at least 10% slower. Record GC pause p50, p99 and maximum, allocation rate, and generated-code counters.
- Document source, FASL, image, network, FFI, environment, and CLI trust boundaries. Treat FASLs and images as trusted code. Protect the ASDF cache with content hashes and permission checks. An untrusted-code sandbox and signed FASLs are outside the assumed 1.0 scope.
- Fuzz the reader, FORMAT, FASL and image decoders, pathnames, external formats, and compiler inputs. Bound bignum growth, reader nesting, and hash flooding. Keep the CLHS default of `T` for `*read-eval*` and offer a safe reading API (FR-S03).
- Keep unsafe Rust in `ncl-sys` and document safety invariants. Run Miri, ASan, and TSan. Enforce W^X, macOS MAP_JIT, and FASL/image integrity checks. Provide a vulnerability reporting path.
- Pin checksums, produce an SBOM and third-party notices, add a root license and a license check, verify reproducibility, and publish attestations and instructions for validating them. Verify lockfile hashes for users. Run gitleaks in CI for FR-S05.

### Publication evidence (FR-V)

Tie each published claim to an artifact from the exact release commit and record a one-command reproduction. Verify naming and distribution license terms. The NCAR Command Language already uses NCL, so the public name needs review. Rehearse installation, upgrade, and removal on four clean targets and with nix. Publish known issues, support and deprecation policies, and the minimum OS and libc versions with CI evidence. V-1 determines the evidence-backed comparison wording for publication.

### Engineering contracts

- [Extension API and ownership](../design/extension-api.md) defines package names, the seven-column ownership format, and builtin registration through `ncl-stdlib::register_all`. The `conformance/ownership/check.py` checker rejects duplicate rows, unknown SB-* rows, and kind mismatches, and reports missing coverage by package. The 978 ANSI symbols remain a separate inventory.
- The SBCL extraction script is `conformance/sbcl/extract-surface.lisp`. Surface tables record platform, symbol kind, external status, and function or macro lambda lists. They support ownership validation and must be supplemented by the V15 behavior checks.
- [Compiler pipeline](../design/compiler-pipeline.md) and [HIR](../design/hir.md) define pass boundaries. Run the IR verifier at each pass boundary and keep generated-code and register-allocation checks on both native architectures.
- [Crate map](../design/crates.md) and the [coding standards](../design/coding-standards.md) govern feature ownership and Rust boundaries. Planned crate names describe ownership only where the target crate has yet to land.
- [Development](development.md) records current commands and the landing coverage gate. FR-D04 requires CI on four targets for 1.0. The current general CI workflow exercises x86-64 and AArch64 Linux, with optimized tests on x86-64 Linux. The release workflow covers four targets.

## Verification layers

| Layer | Check |
|---|---|
| V0 | Run Rust unit and integration tests, test classification, and the normal dependency check. Fail on zero tests. |
| V1 | Compare ANSI test-name sets on four targets under `safety-3` and `speed-3-safety-1`. Generate the SBCL baseline that day on the same target and under the same policy as NCL. Pass `--policy` and `--source-revision` to both runner subcommands. |
| V2 | Compare fixed-seed ansi-test random tests, including RTP and loop forms. |
| V3 | Generate programs in a defined subset and compare NCL's policy matrix with SBCL. |
| V4 | Run IR and register-allocation checkers, optimization bisection, TLC, and trace validation. Require zero protocol violations in unmodified runs. Verify that TLC rejects a deliberately invalid specification and that trace validation detects a deliberate implementation defect. Fail on a protocol change without a corresponding specification update. |
| V5 | Run GC and concurrency stress, heap checks, signal torture, and Miri, ASan, and TSan. |
| V6 | Fuzz and check the trust boundaries in FR-S. Require a passing gitleaks CI job for FR-S05. |
| V7 | Run the 64-case paired cl-bench comparison with at least five measured runs each for NCL `default` and SBCL. Retain the raw JSON and per-case times. Run pass-specific microbenchmarks and generated-code checks. |
| V8 | Measure pass times, peak RSS, startup, distribution size, and `compile-file` on ansi-test, alexandria, cl-ppcre, `asdf.lisp`, and a synthetic 2,000-definition file. |
| V9 | Expand the 14-library load and test matrix to the fixed Quicklisp top 100 and compare each test with SBCL. |
| V9n | Nightly `nix flake check` for both implementations across the nerima-lisp manifest on x86_64-linux and aarch64-darwin. |
| V10 | End-to-end SLIME/SLY, LSP stdio with expected responses, DAP, and REPL/debugger via PTY, plus SARIF validation. |
| V11 | Verify installation, image restore, signals and exit status, and the FR-K01 release artifacts on four targets. Record signing and notarization with allow-jit on macOS, the libc/linkage policy on Linux, provenance, SBOM, reproducibility, and debug symbols. |
| V12a | Run a 24-hour soak before 1.0 with zero crashes and bounded RSS. |
| V12 | Run the user-workload production canary after 1.0. |
| V13 | Compare tier 0, optimized, tier 1, and forced-deopt results under GC stress. Test deoptimization for every speculation and require zero tier mismatches. Record the cl-bench improvement required by FR-M02 with the V7 evidence. |
| V14 | Run mutation, test classification, and compile-fail checks. |
| V15 | Compare per-test outcomes for SBCL's `tests/` and contrib suites on the same day. |
| V16 | Compare supported ANSI cases and run cl-bench on WASM with Wasmtime. |

Fail closed when a required run selects zero tests or lacks an artifact.

## Lane schedule

Start with R-0. R-1 takes priority among the recovery lanes because a broken harness prevents ANSI measurement. Follow the milestone gates below; D-38 lists the contract lanes permitted to proceed outside their order. The L0–L5 implementation lanes retain their dependencies unless a row below replaces them.

The combined NCL and nerima-lisp schedule allows up to 16 concurrent lanes including integration (W-D6), with at most six during M1 (D-40).

Run implementation work through M1 to M5 in order. Start each milestone only after the previous gate passes (D-37). Contract-only lanes C-2, C-4, C-5, C-7, and C-8 may proceed outside that order (D-38). Schedule `packages/sys` changes one lane at a time: the GC frame-corruption fix, L1-4a page heap, then RS-1a (D-39).

Give each lane its own workspace and keep shared paths under one owner at a time. Run CI polls at least five minutes apart and store transient artifacts outside worktrees. Cross-repository pushes require authorization naming the repositories and target branches. After each authorized push to a nerima-lisp repository, verify that its SBCL nix flake check passes.

### Recovery and design contracts

| Lane | Work | Prerequisite | Acceptance |
|---|---|---|---|
| R-0 | Map the 11 unlanded lanes to jj changes and candidates. | First, serial | Heads and main conflict estimate |
| R-1 | Fix ANSI harness startup during `gclload1.lsp`; its scope includes runtime `load.rs` and `packages/lib/pathnames`. The reproduced blocker is a reader/eval crash loading the quoted list in `cl-symbol-names.lsp`. | R-0 | Zero harness errors; reader/eval reproducer passes |
| R-2 | Recover the page heap (L1-4a). | R-0 | V5 and coverage |
| R-3 | Recover the HIR boundary (L3-1). | R-0 | HIR verifier |
| R-4 | Recover Rust lint policy (L1-11 stage 2). | R-0 | Clippy |
| R-5 | Recover signals from compiled code (L1-1.2). | R-0 | Typed condition and trap return tests |
| R-6 | Recover startup work. | R-0 | Startup checks and timings |
| R-7 | Recover reader work (L1-6). | R-0 | Reader tests |
| R-8 | Recover remaining numbers work (L1-7). | R-0 | Number and coverage checks |
| R-9 | Recover paired benchmark comparison (L0-3b). | R-0 | Paired results and the remaining handoff checks |
| R-10 | Recover nightly checks, including the TSan failure in `packages/sys/src/stw.rs`. | R-2 | Passing nightly |
| C-1 | proptest exception, classification checker, TLC CI, compile-fail and mutation harnesses. | R-4 | Each gate rejects an injected violation |
| C-2 | Design contracts for tiering/deopt/OSR, e-graph placement, concurrent GC and fork, SIMD, WASM, lockfile, LSP, DAP, and `libncl`; review SBCL compiler sources. Hand off lockfile, LSP, and DAP contracts to TL-2, TL-5, and TL-6 with AC-6, AC-15, and V10 evidence. | None | Reviewed contracts and handoffs |
| C-3 | Threat and trust models, license inventory. | None | Documents and license CI |
| C-4 | Repository plan (FR-R04), decision register, names. | None | Strict MkDocs build |
| C-5 | Quicklisp top-100 selection, harness design, manual and option matrices, latest-SBCL pin maintenance. | None | Matrix checks |
| C-6 | CI time budget, poll interval, and out-of-worktree artifacts. | None | Timing record |
| C-7 | Context map, glossary, ADRs, architecture checks, RS03/RS11/RS12 policy. Update the ownership map after the object split. | None | Architecture checks |
| C-8 | Repository manifest, mapping for the 151 internal symbols and affected public APIs (N02/N02a), `cl-host-kit` backend design. | C-2 | Mapping and manifest |

PR #87 includes the FR-M09 design, “Native debug and unwind information”.

### Retained implementation lanes

The [retained lane table](retained-requirements.md#lane-prerequisites) lists the prerequisites and acceptance conditions for each lane.

| Lanes | Work | Dependencies and evidence |
|---|---|---|
| L0-1–L0-6 | Scoreboard, shared design contracts, performance baselines, test harnesses, four-target CI, and the ANSI symbol matrix. | Freeze L0-2 before Wave 1. L0-4 fixes the seed count and checks seeded failures. L0-5 verifies four-target CI. |
| L1-1–L1-4 | Compiled conditions, stacks/signals, code publication, and heap/GC. | Follow L0-2. L1-4's object work follows L1-10. The appropriate TLC models and stress checks must pass. |
| L1-5–L1-9 | FORMAT, reader, numbers, printer, and streams. | Follow L1-1. The printer follows FORMAT. Verify corresponding ANSI chapters. |
| L1-10, L1-11 | Split feature ownership out of `ncl-object` and apply the lint policy. | Follow L0-2. Check test counts, dependency graph, and Clippy. |
| L2-ch3, L2-ch4, L2-ch5/14/17, L2-ch6, L2-ch7, L2-ch8, L2-ch9, L2-ch10/11, L2-ch12, L2-ch13/16, L2-ch15/18, L2-ch19/20, L2-ch24/25 | ANSI coverage by chapter. | Follow foundational L1 work. LOOP follows the chapter 5 lane, structures follow CLOS, conditions follow L1-1, numbers follow L1-7, and hash/arrays follow the GC rehash work. |
| L3-1–L3-5 | HIR, tail calls, folding and compiler macros, type inference, and inlining. | L3-1 follows L0-2 and gates later passes. Inlining follows L3-3. Check the verifier, allocation, RTP, and the generated code. |
| L3-6–L3-10 | Unboxing and GC maps, escape analysis, loop optimization, dispatch, and argument lowering. | L3-6 and L3-8 follow L3-4. L3-7 follows L3-2 and L1-4. L3-9 follows the CLOS lane and L3-3. L3-10 follows L3-1. |
| L3-11–L3-15 | Register allocation and instruction selection, diagnostics, FASL/images, compiler performance, and optional FR-C20 PGO. M-4 owns FR-M04/FR-C19 SIMD. | L3-11 follows L3-6. L3-12 follows L3-4. L3-13 follows L1-3. L3-14 follows L0-3. L3-15 follows L3-6 and retains optional PGO only. |
| L4-1–L4-4 | Threads, FFI, OS/socket APIs, and ASDF/UIOP. | Threads follow L1-4 and L1-2. FFI and OS follow L1-2. ASDF/UIOP follow L2-ch24/25. |
| L4-5–L4-8 | Introspection/SLIME/SLY, debugger and tools, CLI startup, and library matrix. | L4-5 follows L3-13, L4-6 follows L3-13 and L1-2, L4-7 follows L1-2, L4-8 follows L4-4 and prepares the FR-G10 upstream proposals. Obtain separate approval before opening each PR. Verify V9 and V10. |
| L5-1–L5-5 | Release, security/fuzz, crash reporting, documentation, soak and canary. | L5-1 and the L5-5 soak follow the beta gate. Tag after AC-1–AC-16 and the workspace coverage gate. L5-2 follows L0-4, L5-3 follows L1-2, and L5-4 follows the feature lanes. Split L5-5's soak and canary across 1.0. |

### Additional implementation and release lanes

| Lane | Work | Prerequisite | Acceptance |
|---|---|---|---|
| RS-1a–RS-1d | Branded GC handles in sys/object, runtime, libraries, compiler. | R-2, L1-10, C-7 | Compile-fail tests and zero raw `Word` values in public signatures outside the kernel adapter |
| RS-2 | HIR typestate. | R-3 | Compile-fail tests |
| RS-3 | Builtin registration and ownership proc macro. | C-7 | Zero handwritten registration |
| X-1–X-7 | SB-* behavior for ext, thread/concurrency, alien/sys, POSIX/sockets, Unicode, cover/sprof/introspect, and remaining contribs, respectively. | C-5 and corresponding L lanes | V15 |
| T-* | Convert tests in crates without a feature lane. Feature lanes convert their own crates. | C-1 | Classification ratchet |
| TLA-1–TLA-6 | Model and trace protocol transitions. | C-1, C-2 | Pass V4 for the relevant protocols before M-1, L1-2, L4-1, M-2, and L1-3 land |
| S-1–S-4 | Fuzz, input limits, memory safety, supply chain. | C-3, L0-4 | Zero fuzz crashes, SBOM, and passing gitleaks CI for FR-S05 |
| M-1 | Concurrent and parallel GC, including fork coordination. | R-2, L1-4, GC TLA+ model | Pause budget and V5 |
| M-2 | Native tiering, speculative optimization, deopt and OSR. | R-3, L3-4, L3-11, L1-2, deopt TLA+ model | Per-speculation deopt tests, zero tier mismatches in V13, and a demonstrated cl-bench improvement |
| M-3 | E-graph optimization. | R-3, C-2 | cl-bench and seeded-rule checks |
| M-4 | Own the public SIMD API, AVX2/NEON code generation, and on-device acceptance. | L3-6 and L3-11 | SB-SIMD tests, including ARM64, and device acceptance |
| M-5 | FR-M05–FR-M07 tooling coordinated with TL. | L4-5, L3-12, L4-4 | V10 |
| M-8 | WASM target. | Start after C-2 records the WasmGC versus linear-memory comparison and selection; also requires R-3 and L3-11. | V16 and the selected collector evidence |
| M-9 | FR-M09 debug information: DWARF/CFI, JIT registration and retirement. | L3-13 for the FASL record format. | Perf and LLDB acceptance on release artifacts; TL-8 supplies the macOS x86-64 runner and records artifact, environment, and result per target. |
| TL-1–TL-4 | CLI grammar/help/options, project and lockfile, test runner, formatter and linter. | TL-1 follows L4-7. TL-2 and TL-3 follow L4-4. | V10 and CLI tests |
| TL-5–TL-7 | LSP, DAP, documentation, and benchmarks. | TL-5 and TL-6 follow L4-5 and L3-12. | V10 and CLI tests |
| TL-8 | Installer, toolchain pinning, macOS x86-64 runner, and coordination of per-target artifacts, environments, and results with M-9 and O-1. | None | Runner verification and per-target release evidence |
| O-1–O-12 | Implement the corresponding FR-O item per lane. O-1 owns `libncl` distribution and embedded LLDB acceptance; O-4 owns profiler and coverage UX. | O-1 follows L3-13, C-2, and M-9 FR-M09 JIT registration. O-2 and O-3 follow L4-6 and FR-C17. O-9 follows L4-2. Others follow the corresponding L lanes. | Feature and per-target artifact tests |
| N-1 | Add the NCL implementation and package set to `cl-nix-forge`. | C-8 | Passing SBCL flake check |
| N-2 | Consolidate `cl-host-kit` with the SBCL backend first. | C-8 | All dependents pass on SBCL |
| N-3 | Revise organization policy. | C-8 | Updated policy |
| N-4–N-7 | Add NCL support in dependency order. N-4 starts with `cl-weave`, `cl-host-kit`, `cl-concurrent-kit`, `cl-json-kit`, `cl-codec-kit`, `cl-date-kit`, `cl-cli`, `cl-tty-kit`, and `cl-parser-kit`. N-5 covers intermediate libraries such as `cl-http-kit`, `cl-http-message-kit`, `cl-process-kit`, and `cl-log-kit`. N-6 covers the cl-cc family and N-7 covers applications. | N-2, X lanes, FR-N02a APIs | V9n |
| V-1–V-3 | Audit claims and reproduction, rehearse the release, publish known issues and support. | Before 1.0 | V11 |
| D-1 (lane) | Dogfood NCL as the organization's CI default. | N-4–N-7 | AC-14 |

N-1 through N-3 can proceed after C-8 before the compiler work finishes. During RS-1, use typed handles for new runtime code. FR-R01–FR-R04 are tracked in R-0, R-1, C-6, and C-4, respectively. For FR-R01, match the 11 unlanded lanes to local jj changes and remote candidates, recording each change ID and its conflicts with `main`. FR-R02 restores the ANSI harness as the first recovery priority. FR-R03 requires full workspaces, a candidate CI time budget, and the artifact and polling rules above. FR-R04 keeps the wave plan and roadmap current in the repository.

### Accepted amendments and open item

The amendment ledger is an internal project record held outside this repository. The plan adopts the changes below. The coverage-gate choice remains open, so D-21 stays in force.

| Item | Plan update |
|---|---|
| C-2c | C-2 owns the lockfile, LSP, and DAP contracts. Hand off to TL-2, TL-5, and TL-6 with AC-6, AC-15, and V10 evidence. |
| WASM GC comparison | C-2 assigns a sub-lane to compare WasmGC and linear-memory collection. Record inputs, engine settings, raw observations, unobservable metrics, and the selection basis before M-8 starts. |
| SIMD | M-4 owns FR-M04/FR-C19, including the public API, AVX2/NEON code generation, and device acceptance. L3-6 and L3-11 are prerequisites. L3-15 retains optional PGO only. |
| Debug information | M-9 owns FR-M09 DWARF/CFI, JIT registration and retirement, and perf/LLDB acceptance on release artifacts. L3-13 owns the FASL record format and reader; O-4 owns profiler and coverage UX; O-1 owns `libncl` distribution and embedded LLDB acceptance. |
| Target evidence | M-9 and O-1 record artifacts, environments, and results for FR-D04 on each target. TL-8 owns the macOS x86-64 runner. |
| R-1 blocker | The lane retains its runtime `load.rs` and `packages/lib/pathnames` scope. The reproduced blocker is a reader/eval crash loading the quoted list in `cl-symbol-names.lsp`. |
| Coverage gate | The previous A/B/C selection remains open; no gate is selected here. See Open conditions. |

### Open conditions

Fix the GC pause, RSS, and REPL latency budgets after the baseline measurements and before 1.0. The plan assumes four weeks for dogfooding pending a duration decision. The coverage-gate choice A/B/C remains open; D-21 keeps changed-path coverage for landing and the 95% workspace coverage gate for release tagging. L5-1 applies [FR-K01](retained-requirements.md#language-compiler-and-runtime-requirements) by choosing and documenting a minimum glibc version or distributing a statically linked musl build on Linux. C-1 records the audited proptest dependency set.
