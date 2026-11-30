# NCL

NCL is a Rust-native Common Lisp implementation. The 1.0 target includes
ANSI Common Lisp, SBCL public APIs and contribs, and NCL-specific extensions.
The release comparisons use the latest SBCL measured on the same day.

The previous interpreter, VM, and syntax crates were removed. The workspace
now connects the reader-to-native pipeline, and <code>ncl --eval</code> can
evaluate source forms.

Start with [Getting started](getting-started.md), then use the
[API reference](reference/api.md) for the language and CLI surface.
[Core concepts](guide/core-concepts.md) explains the workspace layers.
[Compatibility](reference/compatibility.md) describes the target.
The [wave plan](project/wave-plan.md) lays out the release gates and lanes.

The documentation is built from this directory with the configuration in
<code>docs/mkdocs.yml</code>.
