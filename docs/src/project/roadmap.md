# Roadmap

NCL 1.0 targets ANSI Common Lisp and SBCL behavior on x86-64 and AArch64
on Linux and macOS. The [wave plan](wave-plan.md) defines the release
criteria, requirements, verification layers, and lane dependencies.
[Project decisions](decisions.md) records why the scope and gates changed.

## Recovery, contracts, and implementation

| Lanes | Work and dependencies |
|---|---|
| R-0–R-10 | Inventory unfinished work, repair the ANSI harness first, and recover the heap, HIR, lint, compiled-signal, startup, reader, numbers, benchmark, and nightly work. |
| C-1–C-8 | Establish test and design contracts, threat and trust models, the repository plan, compatibility matrices, run procedures, architecture checks, and migration design. C-2 through C-7 can run with recovery. C-1 follows R-4, and C-8 follows C-2. |
| L0–L3, RS, X | Establish the native contracts and verification infrastructure. Fix runtime blockers, complete ANSI coverage by chapter, implement optimization passes and Rust safety contracts, and compare SB-* APIs and contrib behavior. |
| M, L4, TL, O | Deliver SMP with parallel/concurrent GC, speculative tiering with deopt and OSR, e-graphs, SIMD, WASM, runtime and ecosystem APIs, CLI and developer tooling, and the selected features from other implementations. |
| N-1–N-7 | Prepare the organization Nix packages and policies and consolidate the SBCL backend in `cl-host-kit` after C-8. Add NCL backends in dependency order as their public APIs become available. |
| T, TLA, S | Convert tests to properties and state-machine checks, model concurrent protocols before implementation lands, and verify security and supply-chain requirements. |
| D-1, V-1–V-3, L5 | Run dogfooding and the 24-hour soak, verify publication claims and distribution on all four targets, and close the 1.0 release gates. Run the production-workload canary after 1.0. |

## Release evidence

Use the latest SBCL on the same day for compatibility and performance
comparisons. The ANSI test-name inclusion check covers all four targets and
two policies. The performance gate covers 64 cl-bench cases, excluding
`WALK-LIST/MESS`. The geometric mean must be at most SBCL's, and every case
must be within 1.5 times SBCL's time.

The library tests cover the Quicklisp top 100 and the fixed nerima-lisp
manifest. AC-14 applies to the repositories in that manifest. FR-N05 also
requires building nixpkgs Lisp packages with NCL through `cl-nix-forge`.
SB-SIMD includes ARM64, which SBCL added in 2.6.7.

The [1.0 criteria](wave-plan.md#project-acceptance-criteria) also require
matching SBCL behavior tests, interactive tooling, and release and support
evidence. Landing uses the changed-path coverage policy. Tagging requires
at least 95% workspace regions coverage.
