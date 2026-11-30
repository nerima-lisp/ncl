# Retained requirements and implementation lanes

This checklist gives the feature requirements and lane prerequisites behind AC-8 and AC-9 in the [Wave plan](wave-plan.md#project-acceptance-criteria). It summarizes the 2026-11-07 specification, an internal project record outside this repository. The [current decisions](decisions.md) and [Wave plan](wave-plan.md) govern the release criteria, verification layers, and later assignments.

## Language, compiler, and runtime requirements

Each row applies to 1.0 except where it specifies an optional or conditional item. AC-1 and [the verification layers](wave-plan.md#verification-layers) define the comparison and test matrix.

| ID | Requirement and acceptance evidence |
|---|---|
| FR-A01 | Signal typed CL conditions for compiled type, arity, bounds, unbound variables and undefined functions. Provide condition slots and the `USE-VALUE` and `STORE-VALUE` restarts where CLHS requires them. A handler around `(car 1)` catches `type-error` and reads datum `1`. |
| FR-A02 | Guard control, binding and foreign stacks and expose `--control-stack-size`. Rearm guards after signaling `storage-condition`. Catch two successive stack exhaustions in one process. |
| FR-A03 | Signal `storage-condition` on heap exhaustion and expose `--dynamic-space-size`. A run with a reduced heap limit can catch the condition. |
| FR-A04 | Preserve typed errors through trampoline boundaries. Report the condition type, report text and backtrace for an unhandled error. An unhandled `type-error` report includes the condition type and datum. |
| FR-A05 | Implement every CLHS 22.3 directive and `FORMATTER`, and expand constant format strings at compile time. Match SBCL's section 22.3 pass set. |
| FR-A06 | Provide callable `READ`, `READ-FROM-STRING`, `READ-DELIMITED-LIST`, `SET-MACRO-CHARACTER` and `SET-DISPATCH-MACRO-CHARACTER`. Support the standard readtable, potential numbers, sharpsign labels and readtable case. Match chapters 2 and 23. |
| FR-A07 | Run the scoreboard by policy without using missing features in its harness. Keep per-test condition types and messages, failure classifications and historical results in artifacts. |
| FR-A08 | Provide `sigaction` support in `ncl-sys` for SIGSEGV, SIGBUS, SIGPIPE, SIGINT, SIGTERM, SIGCHLD and SIGPROF. Test per-thread masks and async-signal-safe handling with signal torture. |
| FR-A09 | Allocate executable code in shared pages sized through `sysconf`, collect code, enforce W^X and MAP_JIT, and maintain the AArch64 instruction cache. Define 100,000 functions without exhausting mappings and pass AArch64 Linux CI. |
| FR-B00 | Record status and test references for all 978 COMMON-LISP external symbols and check the matrix mechanically. Reject an implemented-function claim with an empty function cell. |
| FR-B01 | Cover chapter 3, including `MACROEXPAND`, its hook, `&ENVIRONMENT`, symbol macros, `COMPILER-MACRO-FUNCTION`, `CONSTANTP`, `SPECIAL-OPERATOR-P`, and `FUNCTION-LAMBDA-EXPRESSION`. Implement `WITH-COMPILATION-UNIT`, `LOAD-TIME-VALUE`, every `EVAL-WHEN` mode and both load-form functions. Preserve literal similarity, coalescing and circular FASL literals, same-file redefinition rules and safe call errors. |
| FR-B02 | Cover chapter 4, including complete `SUBTYPEP` for member, satisfies, cons, array and numeric range types, plus upgraded array element types and `COERCE`. |
| FR-B03 | Cover chapters 5, 14 and 17, including `DEFINE-MODIFY-MACRO`, `CONSTANTLY`, `COMPLEMENT`, the full list and sequence surfaces, and all combinations of `:key`, `:test`, `:test-not`, `:start`, `:end` and `:from-end`. |
| FR-B04 | Complete chapter 6 LOOP, including `LOOP-FINISH`. |
| FR-B05 | Complete chapter 7 CLOS, including class precedence under multiple inheritance, `CHANGE-CLASS`, class redefinition and instance update, method addition and removal, generic-function creation, EQL specializers, both forms of method combination, slot and accessor protocols, missing methods, object printing and description. |
| FR-B06 | Complete chapter 8 structures, including copying, inclusion, typed and named structures, initial offsets, printing, BOA constructors and redefinition. |
| FR-B07 | Complete chapter 9 conditions and restarts, including debugger hooks, signal break controls, interactive restarts, and the full restart option set. |
| FR-B08 | Cover chapters 10 and 11, including `GET-PROPERTIES`, package iteration, COMMON-LISP package constraints and package locks. |
| FR-B09 | Cover chapter 12, including arbitrary-precision integer arithmetic with subquadratic multiplication and division and divide-and-conquer decimal output, ratios, complex numbers, distinct single and double floats, traps and IEEE values, readable round trips, random state, byte functions and numeric type rules. |
| FR-B10 | Cover chapters 13 and 16 with Unicode 18 data, character names, case folding, and distinct `BASE-CHAR` and `CHARACTER` types. |
| FR-B11 | Cover chapter 15 with all upgraded array element types, displaced and adjustable arrays, fill pointers and bit operations. |
| FR-B12 | Cover chapter 18 with hash-table iteration and consistent `SXHASH`. |
| FR-B13 | Cover chapters 19 and 20 with logical and wild pathnames, translations, namestring parsing, and file operations including rename, directory creation and author queries. |
| FR-B14 | Cover chapter 21 with all composite streams, sequence I/O, listen and output controls, file positions, external formats, binary element types and bivalent streams. |
| FR-B15 | Cover chapter 22 with pretty printing and dispatch tables, circularity, unreadable-object printing and all `WRITE` keywords. |
| FR-B16 | Cover chapter 24 with `REQUIRE`, `PROVIDE`, `*MODULES*`, `*FEATURES*` and all `COMPILE-FILE` and `LOAD` keywords. The target feature identity follows D-15. |
| FR-B17 | Cover chapter 25 with `DESCRIBE`, `INSPECT`, `DISASSEMBLE`, `TRACE`, `STEP`, `TIME`, `ROOM`, `APROPOS`, `SLEEP`, universal time with time zones and daylight saving, and implementation, machine and software information. |
| FR-B18 | Document every implementation-defined item required by [CLHS 1.5.1.2](https://www.lispworks.com/documentation/lw51/CLHS/Body/01_eab.htm). Documenting implementation-dependent behavior is encouraged. |
| FR-C00 | Carry Common Lisp semantics and types in HIR and lower it to MIR. Run the HIR verifier after each pass. |
| FR-C01 | Analyze and convert local calls with let and assignment conversion and contification. Verify a nonescaping `FLET` allocates no closure. |
| FR-C02 | Optimize self, mutual and general tail calls below `(debug 3)`. Run ten million tail calls. |
| FR-C03 | Use flat and shared closures and lambda lifting. Demonstrate improvement in a microbenchmark. |
| FR-C04 | Record known-function properties, type derivations and source transforms in Rust. Fold `(+ 1 2)` and emit a note and retain the call for `(car 1)`. |
| FR-C05 | Apply user-defined compiler macros and honor `NOTINLINE`. Test an expansion of `DEFINE-COMPILER-MACRO`. |
| FR-C06 | Honor `INLINE`, `NOTINLINE` and `MAYBE-INLINE`. Save inline expansions, model costs and inline across functions within a file. Check the generated code for eliminated calls. |
| FR-C07 | Infer CL types and numeric ranges using forward and branch constraints, ftypes and loop induction bounds. Require zero RTP mismatches. |
| FR-C08 | Enforce declarations at safety 1 and above and trust them at safety 0. Optimize type, arity, keyword and bounds checks as policy allows and compare generated checks across policies. |
| FR-C09 | Keep machine-sized integers, floats, complex doubles, SAPs and characters unboxed in registers and stack slots until escape. Allocate zero bytes in a million-iteration double-addition loop. 128-bit register-pair arithmetic is optional. |
| FR-C10 | Optimize generic arithmetic at every arity, with package-qualified operators and bignum overflow fallback. Use word operations for modular idioms and optimize shifts, bit fields, population count and division by constants. Check that `(logand (+ a b) #xFFFFFFFF)` lowers to word arithmetic. |
| FR-C11 | Specialize typed sequence operations and array access, use word-wise bit-vector operations and resolve constant keyword arguments. Check generated code and microbenchmarks. |
| FR-C12 | Lower case and type tests with jump tables and layout checks where applicable. Return multiple values without a memory area when the count is known. Define a convention for unknown counts and reduce nonlocal-exit costs. Check generated code and microbenchmarks. |
| FR-C13 | Honor `DYNAMIC-EXTENT` and stack-allocate proven nonescaping values. Inline TLAB allocation, omit redundant barriers for new objects and sink allocations. Check bytes allocated. Arenas are optional. |
| FR-C14 | Perform loop-invariant code motion, induction-variable simplification and strength reduction, and remove redundant bounds checks. Unswitching and unrolling are optional. Check allocation volume. |
| FR-C15 | Apply global value numbering, common-subexpression elimination, copy propagation, sparse conditional constant propagation, unreachable-code notes, jump threading, hot/cold placement and trap-based error paths across HIR and MIR. Check allocation volume. |
| FR-C16 | Cache CLOS dispatch and effective methods, optimize constant slot access and construction, and inline structure access with typed slots and constant-time type checks. Dispatch time stays within 1.5 times SBCL. Sealing is optional. |
| FR-C17 | Provide specialized internal and external entry points, fixed-arity fast paths, `&OPTIONAL` and `&KEY` processing without constructing a rest list, and redefinition-safe function calls. Verify an allocation-free keyword call. |
| FR-C18 | Optimize across forms under `:block-compile` and `WITH-COMPILATION-UNIT`. Verify cross-form inlining. |
| FR-C19 | Provide the AVX2 and NEON SIMD API and SB-SIMD acceptance required by FR-M04. |
| FR-C20 | Profile-guided optimization is optional. |
| FR-C21 | Support `DEFGLOBAL`, always-bound variables and constant inlining. |
| FR-C22 | Define how debug policy and optimization affect variable visibility, frames, source paths and frame pointers. Debugger requirements depend on these guarantees. |
| FR-C23 | Keep per-pass verification and dumps, optimization bisection and fuel, and a register-allocation checker. Locate the pass responsible for an injected miscompilation. |
| FR-D01 | Split live ranges, reuse spill slots, assign values live across calls to callee-saved registers consistently with GC maps, coalesce moves, and use graph coloring at `(speed 3)`. Use the allocation checker as the test oracle. |
| FR-D02 | Fold addressing modes and immediates, combine comparisons and branches, and apply peephole instruction selection. |
| FR-D03 | Describe unboxed values as nonpointers in GC maps before FR-C09 unboxing. |
| FR-D04 | Build and test on x86-64 and AArch64 Linux and macOS in CI. |
| FR-D05 | Produce reproducible native FASLs with code, relocations, constants, debug data, magic, version, and feature and policy fingerprints. Reject malformed files with `invalid-fasl`. |
| FR-D06 | Save executable images with toplevel and runtime-option controls. Validate image and runtime versions. Compression follows FR-O01. |
| FR-D07 | Implement `DISASSEMBLE` through `ncl-disasm`. |
| FR-D08 | Map native PCs to Lisp forms and variable locations and provide profiler maps or jitdump. FR-M09 adds release debug evidence. |
| FR-E01 | Diagnose undefined references after the compilation unit and report known arity, keyword and type errors, constant redefinition and style warnings. |
| FR-E02 | Emit efficiency notes at `(speed 3)` for unknown types, generic arithmetic and boxing. |
| FR-E03 | Return correct `warnings-p` and `failure-p` values from `COMPILE` and `COMPILE-FILE`. |
| FR-E04 | Include file, line and form path in diagnostics. |
| FR-F01 | Implement the paged generational heap, TLAB allocation, card marking, page return, large objects, pinning, heap verification and stress mode. Rehash EQ and EQL tables after moves. |
| FR-F02 | Provide parallel and concurrent marking as required by FR-M01. |
| FR-F03 | Provide weak pointers, finalizers, after-GC hooks, per-thread allocation counts, `ROOM`, GC logs and metrics, and heap dumps. |
| FR-F04 | Cover the bordeaux-threads v2 surface, including thread results, special binding in TLS, synchronization and atomics, interrupts, deadlines, timeouts and timers. |
| FR-F05 | Provide synchronization abstractions including queues, mailboxes and gates under FR-O10. |
| FR-F06 | Support UTF-8, UTF-16, UTF-32, Latin-1 and ASCII, including invalid-input substitution and restarts, and `STRING-TO-OCTETS`. |
| FR-F07 | Support user hash functions, all hash-table weakness modes and synchronization. |
| FR-F08 | Require extensible sequences if the Quicklisp top-100 scan finds usage (X07). |
| FR-F09 | Support separate runtime and toplevel options, init files and noninteractive options, scripts with shebang and EPIPE handling, exit options and hooks, environment settings and cgroup-aware defaults. |
| FR-F10 | Evaluate with native tier 0 under D-33 and X06. Bytecode depends on tier 0 missing the latency budget. |
| FR-G01 | Provide Gray streams for trivial-gray-streams and flexi-streams. |
| FR-G02 | Implement AMOP, including funcallable instances, generic dispatch, effective methods and slot-definition protocols. Pass closer-mop tests. |
| FR-G03 | Cover foreign types, structures, callbacks, calls from foreign threads, errno and varargs including Apple's arm64 stack convention. Provide CFFI and static-vectors support. |
| FR-G04 | Provide `run-program` with pipes, environment and exit status, POSIX services and IPv4, IPv6 and Unix sockets including nonblocking operations. Provide a usocket backend. |
| FR-G05 | Load the upstream ASDF 3.3.7/UIOP distribution, follow XDG cache placement and support contrib loading through `REQUIRE`. Apply the cache protections in D-36. |
| FR-G06 | Run Quicklisp, ocicl and qlot. |
| FR-G07 | Record definition locations, lambda lists and who-calls, who-references and who-macroexpands information in the compiler for introspection. The SLIME and SLY integrations depend on this information. |
| FR-G08 | Provide Swank and Slynk backends and connect with SLIME and SLY. |
| FR-G09 | Start with the 14-library load and behavior matrix and expand to the fixed Quicklisp top 100. Coalton is optional. |
| FR-G10 | Propose `#+ncl` support to upstream projects including ASDF, CFFI, bordeaux-threads and trivial-features. Obtain approval for each upstream pull request before opening it for that package. |
| FR-G11 | Cover the in-scope SBCL contribs, including md5, rotate-byte, posix, CLTL2 environment access, sprof and cover. Use the platform scope and behavior tests in FR-X. |
| FR-H01 | Provide interactive restart menus, frame arguments and locals, frame source and evaluation, nested debugging and `--disable-debugger`. |
| FR-H02 | Provide a low-level debugger for heap corruption. |
| FR-H03 | Provide line editing and history without external crates, multiline input, REPL history variables and SIGINT interruption. |
| FR-H04 | Provide statistical CPU and allocation profiling, deterministic profiling and flamegraph output. |
| FR-H05 | Provide Lisp code coverage at the sb-cover level. |
| FR-H06 | Provide breakpoints and stepping under FR-O03 and FR-TL07. |
| FR-I01 | Report time and memory by pass. Measure throughput and peak RSS on the V8 fixed corpus. |
| FR-I02 | Match or beat SBCL on corpus compile time and load FASLs without recompilation. Set a simple-form REPL latency budget from L0-3. |
| FR-I03 | Use the FR-I02 budget to guide implementation choices including per-form IR arenas with indices, name interning, memoized type operations, macroexpansion reuse, code space, verifier cost, reducing vector rebuilds, parallel file compilation and cache keys. Scope parallel compilation to a thread-safe global environment and include content hash, compiler version, policy and features in cache keys. |
| FR-I04 | Budgets for Rust workspace build time and size are optional. |
| FR-J01 | Remove dead code and use reasoned, self-checking lint expectations. Inherit the common workspace lints, including unreachable-public, unused dependency and dead-code checks. Require Clippy with warnings denied and zero `allow(dead_code)`. |
| FR-J02 | Avoid global locks, hash lookups, boxed trait objects, error-string formatting and builtin-dispatch allocations on hot paths. Use transparent typed views over direct heap operations and audit non-test clones. Check microbenchmarks and disassembly. |
| FR-J03 | Align bounded contexts and terms with CLHS and compiler stages, restrict aggregate mutation to named methods, and map typed errors across context boundaries. Apply the coding standards in review. |
| FR-J04 | Organize crates and modules by feature. Keep tagged words, layouts, heap interfaces, thread context and registry in the object kernel. Move feature state and registration to domain crates. Check the permitted dependency graph and test-count parity across moves. |
| FR-J05 | Put integration tests in each crate's `tests/` and retain only private-invariant tests in `src/`. Evaluate coverage by uncovered regions. |
| FR-J06 | Audit `C-unwind` and implicit panic paths. Use checked access as required by the panic policy and ship release debug symbols separately. |
| FR-J07 | Document every unsafe invariant in `ncl-sys`. Run Miri on eligible code, provide deterministic concurrency checks with std, and run ASan and TSan in CI. |
| FR-J08 | Build and test the complete four-target configuration matrix. |
| FR-J09 | Require the count of existing `too_many_lines` and `unwrap_used` exceptions to decrease monotonically. |
| FR-K01 | Test all four release targets. Sign and notarize builds on macOS with the allow-jit entitlement. Document the minimum glibc on Linux or link statically with musl. Publish debug symbols, an SBOM, provenance attestations and reproducibility evidence. |
| FR-K02 | Version FASLs and saved images, document compatibility, and check distribution version consistency. |
| FR-K03 | Keep `*read-eval*` defaulting to `T` and provide the safe reading API in FR-S03. Reject malformed FASLs under fuzzing, bound reader depth and bignum growth, enforce W^X, and publish `SECURITY.md`. Follow FR-S and D-36 for the trust model. |
| FR-K04 | Record GC logs and crash reports with Lisp and native backtraces. Resolve Lisp names in perf and Instruments. |
| FR-K05 | Document CLI, extensions, implementation-defined behavior, optimization policy and tuning, FFI and threads. Include Unicode data and bundled ASDF license notices. |
| FR-K06 | Enforce the release criteria mechanically. |

## Lane prerequisites

Review and freeze the L0-2 contracts before deploying Wave 1 or later implementation lanes. Use each lane's feature evidence, applicable verification layers, scoreboard changes, and FR-J checks for acceptance. Introduce zero new lint allowances. [Recovery and design contracts](wave-plan.md#recovery-and-design-contracts) describe the R and C work that precedes or supports these lanes.

The alpha gate requires FR-A, FR-F01 and V5 to pass for local developer use. The beta gate requires AC-1, AC-3, AC-6, V2 and V3 for internal noncritical use. L5-1 and pre-release L5-5 work follow the beta gate. V12a runs before 1.0. V12 runs after 1.0 and gates production use.

A prerequisite of Wave 1 means the L1 foundation. The retained schedule leaves FR-C21 through FR-C23 without individual lane assignments.

| Lane | Scope | Prerequisites | Acceptance |
|---|---|---|---|
| L0-1 | FR-A07 scoreboard diagnostics. | None. | The artifact classifies per-test failures. |
| L0-2 | Contracts for HIR, feature and crate boundaries, heap, typed conditions, code space and FASL v1 (FR-C00, FR-J03–J04, FR-F01, FR-A01, FR-A09 and FR-D05). | None. Run as one serial contract lane. | Reviewed contracts. |
| L0-3 | FR-I01 and the V7/V8 baselines. | None. | Paired SBCL and NCL performance reports. |
| L0-4 | V2, V3 and V5 jobs. | None. | Fix the seed count and detect an injected defect. |
| L0-5 | FR-D04 and FR-J08 CI matrix. | None. | Four-target CI and split test steps. |
| L0-6 | FR-B00 symbol matrix. | None. | Check implementation and test references for all 978 symbols. |
| L1-1 | FR-A01 and FR-A04 compiled conditions and reporting. | L0-2. | Catch the condition from `(car 1)`. |
| L1-2 | FR-A02 and FR-A08 stack guards and signals. | L0-2. | Signal torture and the applicable TLA+ and trace checks. |
| L1-3 | FR-A09 code publication and its part of the FR-D08 native debug data. | L0-2. | Define 100,000 functions, pass AArch64 Linux CI, and pass the applicable TLA+ and trace checks. |
| L1-4 | FR-F01, FR-F03 and FR-A03 heap, collector, barrier, weak references, rehashing and verification. | L0-2. Object ownership changes follow L1-10. | V5 and a heap soak. |
| L1-5 | FR-A05 FORMAT. | L1-1. | ANSI 22.3. |
| L1-6 | FR-A06 reader. | L1-1. | ANSI chapters 2 and 23. |
| L1-7 | FR-B09 numbers, including the numeric reader and printer, and the FR-F06 work assigned to those components. | L1-1. | ANSI chapter 12. |
| L1-8 | FR-B15 printer. | L1-5. | ANSI chapter 22. |
| L1-9 | FR-B14, FR-G01 and FR-F06 streams. | L1-1. | ANSI chapter 21 and trivial-gray-streams. |
| L1-10 | FR-J04 object kernel and feature ownership split. | L0-2. | Equal selected-test counts across the moves and a passing dependency graph check. |
| L1-11 | FR-J01, FR-J06 and FR-J07 Rust quality baseline. | L0-2. | Clippy. |
| L2-ch3 | FR-B01 compiler semantics. | Wave 1. | ANSI chapter 3. |
| L2-ch4 | FR-B02 types. | Wave 1. | ANSI chapter 4. |
| L2-ch5/14/17 | FR-B03 macros, lists and sequences. | Wave 1. | ANSI chapters 5, 14 and 17. |
| L2-ch6 | FR-B04 LOOP. | L2-ch5/14/17. | ANSI chapter 6. |
| L2-ch7 | FR-B05 and FR-G02 CLOS and AMOP. | Wave 1. | ANSI chapter 7 and closer-mop. |
| L2-ch8 | FR-B06 structures. | L2-ch7. | ANSI chapter 8. |
| L2-ch9 | FR-B07 conditions and restarts. | L1-1. | ANSI chapter 9. |
| L2-ch10/11 | FR-B08 symbols and packages. | Wave 1. | ANSI chapters 10 and 11. |
| L2-ch12 | Remaining FR-B09 numbers. | L1-7. | ANSI chapter 12. |
| L2-ch13/16 | FR-B10 and FR-F06 characters and strings, including Unicode 18. | Wave 1. | ANSI chapters 13 and 16 and Unicode 18 feature tests. |
| L2-ch15/18 | FR-B11, FR-B12 and FR-F07 arrays and hash tables. | L1-4 rehashing. | ANSI chapters 15 and 18. |
| L2-ch19/20 | FR-B13 pathnames and files. | Wave 1. | ANSI chapters 19 and 20. |
| L2-ch24/25 | FR-B16–FR-B18 environment, evaluator and documentation requirements. | Wave 1. | ANSI chapters 24 and 25. |
| L3-1 | FR-C00 HIR. | L0-2. | HIR verifier. Finish this serial lane before subsequent L3 passes. |
| L3-2 | FR-C01–FR-C03 local calls, tail calls and closures. | L3-1. | Ten million tail calls and zero allocation for nonescaping local calls. |
| L3-3 | FR-C04, FR-C05, FR-C10 and FR-C11 known calls and transforms. | L3-1. | Constant folding and compiler-macro tests. |
| L3-4 | FR-C07 and FR-C08 type inference and policy. | L3-1. | V2 RTP. |
| L3-5 | FR-C06 and FR-C18 inlining and block compilation. | L3-3. | Generated-code inlining checks. |
| L3-6 | FR-C09 and FR-D03 unboxing and GC maps. | L3-4. | Zero allocation in the float loop. |
| L3-7 | FR-C13 escape analysis and allocation. | L3-2, L1-4. | Allocation measurements. |
| L3-8 | FR-C14 and FR-C15 loop and SSA passes. | L3-4. | Microbenchmarks. |
| L3-9 | FR-C16 CLOS dispatch and structures. | L2-ch7, L3-3. | Dispatch benchmarks. |
| L3-10 | FR-C12 and FR-C17 control, multiple values and argument lowering. | L3-1. | Zero allocation in keyword calls. |
| L3-11 | FR-D01 and FR-D02 register allocation and instruction selection. | L3-6. | Register-allocation checker and benchmarks. |
| L3-12 | FR-E01–FR-E04 diagnostics. | L3-4. | Warning tests. |
| L3-13 | FR-D05–FR-D08 FASLs, saved images, disassembly and native debug data. | L1-3. | FASL round trips and startup measurements. |
| L3-14 | FR-I01–FR-I03 compiler throughput and latency. | L0-3. | V8. |
| L3-15 | FR-C19 SIMD overlaps with M-4. FR-C20 PGO is optional. | L3-6. | FR-M04 supplies the required SIMD evidence. |
| L4-1 | FR-F04 and FR-F05 threading and synchronization. | L1-4, L1-2. | Thread stress and the applicable TLA+ and trace checks. |
| L4-2 | FR-G03 FFI. | L1-2. | CFFI tests. |
| L4-3 | FR-G04 OS and sockets. | L1-2. | usocket and `run-program` tests. |
| L4-4 | FR-G05 and FR-G11 upstream ASDF/UIOP and contrib loading. | L2-ch24/25. | ASDF tests. |
| L4-5 | FR-G07 and FR-G08 introspection and Swank/Slynk. | L3-13. | SLIME and SLY end-to-end tests. |
| L4-6 | FR-H01–FR-H06 debugging, REPL, profiling and coverage. | L3-13, L1-2. | V10. |
| L4-7 | FR-F09 startup and shutdown. | L1-2. | CLI tests. |
| L4-8 | FR-G06, FR-G09 and FR-G10 library matrix and upstream proposals. | L4-4. | V9 and approval for each upstream pull request before opening it. |
| L5-1 | FR-K01, FR-K02 and FR-K06 packaging and release. | Beta gate. Tag after the 1.0 criteria and workspace coverage gate pass. | V11. |
| L5-2 | FR-K03 security and fuzzing. | L0-4. | V6 with zero crashes. |
| L5-3 | FR-K04 crash reporting and observability. | L1-2. | Crash reports. |
| L5-4 | FR-K05 and FR-B18 documentation. | The feature lanes. | Strict MkDocs build. |
| L5-5 | V12a soak and V12 production canary. | Beta gate for the 24-hour soak. NCL 1.0 for the canary. | V12a and V12. |
