# Compatibility

NCL targets ANSI Common Lisp, SBCL public APIs and contribs, and ASDF/UIOP.
Its own extensions use NCL-named packages. The
[wave plan](../project/wave-plan.md) records the 1.0 scope and gates.

## Language target

The ANSI language target is the 978 external symbols of the `COMMON-LISP`
package. The compatibility matrices track the SBCL surface and behavior.
The organization migration maps private SBCL references to public APIs
under D-30. NCL-specific extensions are exposed through `NCL-THREADS`,
`NCL-FFI`, `NCL-MOP`, `NCL-GRAY`, `NCL-GC`, `NCL-IMAGE`, `NCL-UNICODE`,
`NCL-OS`, `NCL-EXT`, and `NCL-SYS`.

## Acceptance

D-16 uses the latest SBCL at evaluation time. Measure both implementations on
the same day under the same conditions. AC-1 compares ANSI passing test sets
by target and policy. AC-13 compares behavior using SBCL core and contrib
tests. AC-3 uses the 64 measured cl-bench cases specified in D-34. The
[project decisions](../project/decisions.md) record the original baselines and
their replacements.

## Boundary

The [API reference](api.md) describes the current surface, and the
[architecture](architecture.md) describes the crate layout. The retired
interpreter, VM, and syntax crates ended at commit `d9bbb4ec`.
