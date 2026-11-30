# Project decisions

The current 1.0 scope and gates are in the [wave plan](wave-plan.md).
The decision IDs preserve four source series. `S1` through `S9` identify the
September 15 decisions. `W-D1` through `W-D13` identify the former wave plan
decisions. `N7-D02` through `N7-D14` identify the November 7 specification
decisions. `D-15` through `D-36` identify the revised 1.0 decisions.

## Decision table

The September decision record gives a shared rationale for the series and
records individual reasons where available.

| ID | Decision | Rationale | Source |
|---|---|---|---|
| S1 | Rebuild the NCL core in Rust. | The foundational choices were expensive to reverse. | September 15 decision record, lines 13 and 23 |
| S2 | Build an in-house x86-64 and AArch64 backend covering register allocation, Mach-O and ELF, FASLs, and unwinding. Start with template code generation and optimize afterward. Keep the backend free of external crates. | The foundational choices were expensive to reverse. | September 15 decision record, lines 14 and 23 |
| S3 | Confine audited Rust `unsafe` to `ncl-sys` and forbid it in other crates. | The foundational choices were expensive to reverse. | September 15 decision record, lines 15 and 23 |
| S4 | Design for a shared heap and native OS threads from the first commit, with safepoints, thread-local allocation buffers, and per-thread binding stacks. | The foundational choices were expensive to reverse. | September 15 decision record, lines 16 and 23 |
| S5 | Cover public SBCL extension packages and all 20 contribs in the original scope. Cover the 58 internal symbols referenced by major libraries. | The foundational choices were expensive to reverse. D-29 defines the current behavioral criterion. | September 15 decision record, lines 17 and 23 |
| S6 | Judge acceptance by ANSI pass counts, cl-bench geometric mean, library loading, startup, executable size, and `compile-file` performance against SBCL. | The foundational choices were expensive to reverse. D-16 and AC-1 through AC-6 define the current comparisons. | September 15 decision record, lines 18 and 23 |
| S7 | Implement standard-library builtins in Rust with direct-expansion primitives and Rust-side compiler macros. | The compiler requires these hooks. N7-D05 records the later treatment of ASDF/UIOP. | September 15 decision record, lines 19 and 23 |
| S8 | Retire the interpreter, VM, syntax crates, and `tests/legacy/`. Use ANSI, cl-bench, and library loading as migration gates. | The foundational choices were expensive to reverse. | September 15 decision record, lines 20 and 23 |
| S9 | Use zero external crates, domain-driven boundaries, CLHS terminology, constructor invariants, and Rust best practices. | The source prioritizes the intended end state. D-22 adds a test-only exception. | September 15 decision record, lines 21 and 23 |
| W-D1 | Keep the SBCL-independent core and update the SBCL surface and ownership tables. | No separate rationale recorded. | Previous wave plan, line 17 |
| W-D2 | Expose NCL-specific APIs and exclude SB-* packages. | No separate rationale recorded. W-D9 withdrew this decision. | Previous wave plan, line 18 |
| W-D3 | Limit contrib ports to runtime and development tools. | No separate rationale recorded. W-D9 withdrew this decision. | Previous wave plan, line 19 |
| W-D4 | Implement ASDF/UIOP in NCL using `ASDF/INTERFACE` and `UIOP/DRIVER`. | Carries forward the earlier D-24-3 for ASDF/UIOP. N7-D05 specifies the current implementation approach. | Previous wave plan, line 20 |
| W-D5 | Keep portability-layer `#+ncl` backends in the NCL repository. | W-D10 retained the `#+ncl` approach. D-30 assigns the organization migration to the participating repositories. | Previous wave plan, line 21 |
| W-D6 | Run at most 16 lanes concurrently, including one integration lane. | No separate rationale recorded. The current cap counts NCL and organization lanes together. | Previous wave plan, line 22 |
| W-D7 | Target the architecture and OS combinations specified in W-D12. | W-D12 confirmed the platform selection. | Previous wave plan, line 23 |
| W-D8 | Target SSA optimization and register allocation, parallel GC, speculative tier 1 with deopt and OSR, SIMD, and e-graph rewriting. | Extends the earlier D-24-1. D-18 specifies the 1.0 differentiators. | Previous wave plan, line 24 |
| W-D9 | Cover the public APIs of SB-EXT, SB-THREAD, SB-ALIEN, SB-SYS, SB-MOP, SB-GRAY, SB-UNICODE, and SB-DEBUG, plus contribs and the original set of 58 library-referenced internal symbols. | Withdraws W-D2, W-D3, and FR-001. D-29 defines behavioral comparison. | Previous wave plan, line 25 |
| W-D10 | Include `:ncl` in `*features*`, omit `:sbcl`, and use `#+ncl` backends. | Preserves W-D5's portability approach. D-15 reaffirms the feature policy. | Previous wave plan, line 26 |
| W-D11 | Require every ANSI test passed by same-day, same-machine SBCL 2.6.0, a cl-bench geometric mean at most SBCL's, and each of 65 cases within 1.5 times SBCL's time. | Established the original ANSI and performance gates. D-16 and D-34 replace the version and case count. | Previous wave plan, line 27 |
| W-D12 | Target x86-64 and AArch64 on macOS and Linux. | Confirms W-D7. N7-D11 records the same platform set. | Previous wave plan, line 28 |
| W-D13 | Scope contribs to platforms where SBCL 2.6.0 loads them. The historical extraction loaded 18 on macOS arm64 and 20 on Linux x86-64, excluding `sb-simd` and `sb-perf` on macOS arm64. The extraction recorded 312 `sb-simd` and two `sb-perf` external symbols on Linux. | Uses the historical surface extraction. D-16 and fact-check correction 2 supersede the ARM64 `sb-simd` exclusion. | Previous wave plan, line 29, and fact-check correction 2 |
| N7-D02 | Use Lisp-semantic HIR and low-level MIR for optimization. | Opaque builtin lowering loses Common Lisp type and function information. HIR preserves that information while MIR uses machine types. | November 7 specification, §5, line 249 |
| N7-D03 | Implement the page-based generational collector described in `gc-interface.md`. | The old table and mutex design conflicts with FR-J02's lock-free hot paths. | November 7 specification, §5, line 250 |
| N7-D04 | Use native compilation for `EVAL` and improve compiler latency. Add bytecode if measurements show the FR-I02 REPL latency target is unmet. | The latency measurement determines whether to incur the cost of a second execution engine. | November 7 specification, §5, line 251 |
| N7-D05 | Load upstream `asdf.lisp` as Lisp source for ASDF and UIOP. | A Rust reimplementation would add a large surface and risk divergent behavior. | November 7 specification, §5, line 252 |
| N7-D06 | Build in-tree fuzz generators with SBCL as the Lisp oracle and mutators for the reader, `FORMAT`, and FASL. | Preserves the specification's dependency rule at the cost of libFuzzer's coverage guidance. | November 7 specification, §5, line 253 |
| N7-D07 | Keep stub crates outside the workspace until their lanes start. Register a name when its function cell is implemented. | Registering empty function cells would overstate conformance coverage. | November 7 specification, §5, line 254 |
| N7-D08 | Move each crate to a package-by-feature layout in a move-only commit at the start of its feature lane. | Concurrent moves conflict with feature changes. Compare selected test counts before and after the move. | November 7 specification, §5, line 255 |
| N7-D09 | Retain the 95% coverage goal. Remove dead code and move tests. Use the changed-path missed-region rule for landing in the interim. | The changed-path rule permits landing while retaining the coverage target. D-21 distinguishes landing and tagging. | November 7 specification, §5, line 256 |
| N7-D10 | Enable verifiers in tests and CI. Keep a verifier flag and wait for V2 and V3 to pass before disabling verification by default in release builds. | Balances verification and compilation time. | November 7 specification, §5, line 257 |
| N7-D11 | Target Linux x86-64 and AArch64 and macOS x86-64 and arm64. Windows is outside scope. | No rationale recorded. | November 7 specification, §5, line 258 |
| N7-D12 | Keep abort-on-panic in release builds and add debug symbols and a crash handler. | Unwinding across native frames increases the audit cost. | November 7 specification, §5, line 259 |
| N7-D13 | Use Strandh's fast generic dispatch with cached discriminating functions for CLOS. | The specification cites an ELS 2018 summary reporting that Clasp matched SBCL's dispatch speed. | November 7 specification, §5, line 260 |
| N7-D14 | Default to linear scan with live-range splitting and use graph coloring at `(SPEED 3)`. | Measure before choosing the allocator. Keep a regalloc2-style backtracking allocator as a comparison. | November 7 specification, §5, line 261 |
| D-15 | Use `:ncl` as the implementation feature and omit `:sbcl`. Judge compatibility under D-16, D-29, D-23, and the 100 Quicklisp packages selected by reverse dependencies. | Preserves W-D9 and W-D10. D-30 records the source-compatibility migration. | Revised plan §2 and rev1 §3 |
| D-16 | Compare with the latest SBCL at evaluation time. Measure both implementations on the same day. | Replaces the pinned version and fixed timings with paired measurements. Resolves K9 and U2. | Revised plan §2 and §5 |
| D-17 | Require AC-1 through AC-16 before 1.0, including a 24-hour soak and dogfooding. Run the production workload canary after 1.0. | Resolves K6 by setting the release boundary. | Revised plan §2, §3, and §5 |
| D-18 | Require concurrent and parallel GC with SMP, speculative tier-1 optimization with deoptimization and OSR, e-graphs, developer tools, a SIMD API, and a WebAssembly target for 1.0. | Resolves the audit finding about which differentiating features are required. | Revised plan §2 and §5 |
| D-19 | Recover the previous run's unlanded work lane by lane. | Approved plan response. No separate rationale recorded. | Revised plan §2 and rev1 §5 FR-R |
| D-20 | Keep Windows outside the 1.0 platform set. | Approved plan response. No separate rationale recorded. | Revised plan §2 |
| D-21 | Keep the changed-path coverage rule for landing and require 95% workspace coverage for a release tag. | Resolves K11 by specifying the threshold for each operation. | Revised plan §2 and §5, `docs/release.md` |
| D-22 | Use property and state-machine tests. Permit `proptest` only as a development dependency. Specify concurrent protocols in TLA+ and check them with TLC. | The test dependency exception requires corresponding dependency and audit checks. | Revised plan §2 and §5 K5 |
| D-23 | Test every Common Lisp package in the nerima-lisp manifest via `cl-nix-forge` on `x86_64-linux` and `aarch64-darwin`. Include tests, coverage checks, and `program-op` executables. | The systems match the organization's flake targets. FR-N05 also covers building nixpkgs Lisp packages with NCL. | Revised plan §2 and §4 FR-N, fact-check correction 3 |
| D-24 | Use branded lifetimes for GC handles so an unrooted value held across a safepoint causes a compile error. | FR-RS01 makes the rooting invariant checkable at compile time. | Revised plan §2 and §4 FR-RS01 |
| D-25 | Use stable Rust. Reserve date-pinned nightly for Miri and sanitizer CI jobs. | Addresses S13 and records the existing sanitizer practice. | Revised plan §2, fact-check Rust findings |
| D-26 | Use standard-library `proc_macro` for an in-house procedural macro crate. Permit `build.rs` scripts that use only the standard library. | Addresses S10. FR-RS08 assigns generated builtin registration, ownership, and typed-error mappings to the macros. | Revised plan §2 and §4 FR-RS08 |
| D-27 | Switch the organization's CI default to NCL for dogfooding. Require zero regressions attributable to NCL during the period. | AC-14 requires evidence from sustained use. Four weeks is a planning assumption and the duration remains open. | Revised plan §2, §3 AC-14, and §8 |
| D-28 | Run the 24-hour soak before 1.0. | AC-7 checks that RSS stays within its limit during the soak. | Revised plan §2, §3 AC-7, and §6 V12a |
| D-29 | Compare public SB-* API and contrib behavior to same-day SBCL using the upstream core and contrib tests. Require this evidence for 1.0. | AC-13 requires behavior evidence for each test case. | Revised plan §2, §3 AC-13, §4 FR-X01, and §6 V15 |
| D-30 | Add `#+ncl` branches in the 27 affected repositories. Update the organization rules and `cl-nix-forge`, centralize implementation-specific code in `cl-host-kit`, and replace private SBCL references with public APIs. Push to each repository's `main` when the run instructions explicitly authorize the repositories and target. | Landing the `cl-host-kit` SBCL backend first permits migration work before NCL has the necessary APIs. | Revised plan §2 and §7 operating rules |
| D-31 | Use an NCL lockfile with revisions and content hashes. Generate definitions for Nix via `cl-nix-forge`, ocicl, and qlot. | FR-TL03 requires offline builds, vendoring, and hash verification. | Revised plan §2 and §4 FR-TL03 |
| D-32 | Include a WebAssembly target and WASI and browser runtimes in 1.0. | Approved plan response. FR-M08 requires a comparison to select the GC design. | Revised plan §2, §4 FR-M08, and §6 V16 |
| D-33 | Use a baseline native compiler with type feedback at tier 0. Add bytecode only if the latency budget is missed, per N7-D04. | Resolves K7 by defining the tier boundary. | Revised plan §2 and §5 |
| D-34 | Use 64 cl-bench cases and exclude `WALK-LIST/MESS`. Normalize sub-3 ms measurements by repetitions. | The fact check records the approval of the 64-case scope and the normalization implemented in `aaa51bb2`. | Revised plan §2 and §3 AC-3, fact-check NCL findings |
| D-35 | Include the core and valuable features in FR-O for 1.0. Leave C++ and Objective-C integration, GUI and IDE features, mobile, bundled libraries, and additional platforms as later candidates. | Approved plan response. No separate rationale recorded. | Revised plan §2 and §4 FR-O |
| D-36 | Treat FASLs and images as trusted code. Key the ASDF cache by content hash and check permissions. Defer signed FASLs beyond 1.0. | Addresses X1. Deferring FASL signatures is a planning assumption. | Revised plan §2 and §4 FR-S |

## Sources

- September 15 decision record: `ncl-sbcl-class-compiler-decisions.md`,
  identified by `plan-rev1-20261129.md` §1.
- Previous wave plan: `docs/src/project/wave-plan.md` at `f23ca3e9`, §Decisions.
- November 7 specification: `spec-20261107.md` §5.
- Revised plan: `plan-rev2-20261129.md`, with the corrections in
  `factcheck-20261129.md`. The revision defines the ID prefixes in §2.
- W-D4 and W-D8 refer to D-24-3 and D-24-1 in `docs/src/project/wave-plan.md`
  at `bbbc9f8e`, lines 16 and 14, respectively.
