# NCL

NCL is a Rust-native Common Lisp implementation. For 1.0 it targets ANSI
Common Lisp and SBCL public API and contrib behavior on x86-64 and AArch64
on Linux and macOS. Compatibility and performance use the latest SBCL on the
same day. Under [D-15](docs/src/project/decisions.md#decision-table), NCL will
use `:ncl` in `*features*` for 1.0 so libraries can select NCL code with `#+ncl`.

The [roadmap](docs/src/project/roadmap.md) describes the work sequence.
The [wave plan](docs/src/project/wave-plan.md) defines the 1.0 criteria, including
the 64-case cl-bench comparison, support for the Quicklisp top 100 and the
nerima-lisp Nix package manifest, dogfooding, and a 24-hour soak.
[Project decisions](docs/src/project/decisions.md) records choices and sources.
Design contracts are in [docs/src/design/](docs/src/design/).

## Install

The v0.1.1 release supports these four platforms, with a binary for each:

| Platform | Archive |
|---|---|
| x86-64 Linux | `ncl-v0.1.1-x86_64-unknown-linux-gnu.tar.gz` |
| AArch64 Linux | `ncl-v0.1.1-aarch64-unknown-linux-gnu.tar.gz` |
| Intel macOS | `ncl-v0.1.1-x86_64-apple-darwin.tar.gz` |
| Apple Silicon macOS | `ncl-v0.1.1-aarch64-apple-darwin.tar.gz` |

Each archive contains the `ncl` executable at its root. Download the archive and its `.sha256` sidecar from the [v0.1.1 release](https://github.com/nerima-lisp/ncl/releases/tag/v0.1.1). Choose the target from the table above, then verify and extract the archive:

```sh
TARGET=aarch64-apple-darwin
BASE_URL="https://github.com/nerima-lisp/ncl/releases/download/v0.1.1"
ASSET="ncl-v0.1.1-${TARGET}.tar.gz"

curl -LO "${BASE_URL}/${ASSET}"
curl -LO "${BASE_URL}/${ASSET}.sha256"

if command -v sha256sum >/dev/null 2>&1; then
  sha256sum -c "${ASSET}.sha256"
else
  shasum -a 256 -c "${ASSET}.sha256"
fi

tar -xzf "${ASSET}"
./ncl --version
```

## Usage

From the directory containing the extracted binary, evaluate an expression:

```sh
./ncl --eval '(+ 1 2)'
```

The command prints `3` and exits with status 0.
The example was verified with the v0.1.1 `aarch64-apple-darwin` asset.

## Status and limitations

Version 0.1.1 fixes the macOS arm64 `LOAD` crash in v0.1.0: when garbage collection runs while a closure is live in a Lisp parent frame, the program no longer terminates with `SIGSEGV`.

The release workflow builds assets for all four platforms listed above. The earlier [ANSI scoreboard run 40651047770](https://github.com/nerima-lisp/ncl/actions/runs/40651047770) at commit [`d41da4a0`](https://github.com/nerima-lisp/ncl/commit/d41da4a0) reported 21,732 tests, all of which errored before reaching their assertions with the shared compiler front-end `UnsupportedLiteral` failure. The later [ANSI scoreboard run 40827116309](https://github.com/nerima-lisp/ncl/actions/runs/40827116309) on head [`842988a2`](https://github.com/nerima-lisp/ncl/commit/842988a2b998a2babfc5211b9673606c6de41901) did not report `UnsupportedLiteral`; all 21,732 tests errored with `ncl: object error: TypeError`, and 0 passed. This is a separate issue from the macOS arm64 GC crash, and ANSI conformance remains unconfirmed.

The recorded [cl-bench run 40626164969](https://github.com/nerima-lisp/ncl/actions/runs/40626164969) at commit [`215a0f1ff9560e378552b9693ab5d10efca78326`](https://github.com/nerima-lisp/ncl/commit/215a0f1ff9560e378552b9693ab5d10efca78326) reported the results below. The run used the older 65-row inventory. The 1.0 gate uses 64 measured cases and excludes `WALK-LIST/MESS`.

Load failures occur while benchmark source files are loaded. Execute failures occur while a registered benchmark's setup or function runs.

| Status | Rows |
|---|---:|
| Load failure | 38 |
| Execute failure | 27 |
| Passed | 0 |
| Total | 65 |

The recorded [workspace coverage run 40677969202](https://github.com/nerima-lisp/ncl/actions/runs/40677969202) at commit [`aafb21a2c70af214b211a47178a2ee6cf14a5ba9`](https://github.com/nerima-lisp/ncl/commit/aafb21a2c70af214b211a47178a2ee6cf14a5ba9) reported 84.31% Rust workspace region coverage, with 131,620 of 156,112 LLVM code regions exercised. The [wave plan](docs/src/project/wave-plan.md) tracks the remaining ANSI, performance, and library work.

## Development

Install Nix with flakes enabled. Open a development shell before running Rust commands; bare `cargo` may fail to link the binary on macOS:

```sh
nix develop
```

From the development shell, run formatting, lint, and standards checks:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
python3 scripts/check_standards.py
```

For local code changes, run `cargo test -p <crate>` for each changed crate. If a
test under `tests/` changes, run `cargo test -p ncl --test <name>`. General CI
runs debug workspace tests on x86-64 and AArch64 Linux and optimized tests
on x86-64 Linux. The release workflow tests all four targets.

```sh
cargo test --locked --workspace --all-features --all-targets
cargo test --locked --workspace --all-features --all-targets --release
```

Coverage and documentation are separate checks:

```sh
nix run path:.#rust-coverage -- --summary-only --fail-under-regions 95.0
mkdocs build --strict --config-file docs/mkdocs.yml
```

## License

MIT.
