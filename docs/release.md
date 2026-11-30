# Release process

## Version policy

NCL uses `0.y.z` versions until maintainers record a declaration that the command-line and language interfaces are stable in the [project decisions](src/project/decisions.md). Increase `y` for a feature release or an incompatible change. Increase `z` for fixes that preserve documented behavior. After `1.0.0`, use the usual Semantic Versioning rules: major for incompatible changes, minor for compatible features, and patch for compatible fixes.

Keep the version in the root `[workspace.package]` section of `Cargo.toml` and the package version in `flake.nix` equal. Tag releases as `v<version>`. Never move or reuse a tag after pushing it.

## Release decision

Do not tag a release until all of these conditions hold for the same `main` commit:

- Every job in the latest run of [CI](../.github/workflows/ci.yml) for that commit succeeds. The [Conformance scoreboard](../.github/workflows/scoreboard.yml) is a scheduled or manual measurement, not a CI or release gate; retain its run ID and JSON artifact as optional evidence when available.
- The CI coverage report reaches the workspace-wide 95% region goal. CI reports this figure even when it is below the goal; the local command and optional threshold are documented in [development.md](src/project/development.md#rust-coverage).
- The paired `cl-bench` comparison meets AC-3 for all 64 cases, excluding `WALK-LIST/MESS`. Collect at least five measurements per case for each implementation. Save the raw JSON and a Markdown table of the measured times under `conformance/scoreboard/`, with the date, candidate SHA, and target in the filenames.
- Each `ansi-test` inclusion report covers all test names in the matching same-day SBCL baseline. For 1.0, collect Markdown reports under `conformance/scoreboard/` for both policies on every release target. Include the date, candidate SHA, target, and policy in the filenames.

The ANSI comparison must complete, and every test passed by the matching SBCL baseline must pass under NCL. A failure, timeout, harness error, or unexecuted test blocks the release. For 1.0, record all [AC-1–AC-16 results](src/project/wave-plan.md#project-acceptance-criteria), including the completed 24-hour soak and dogfooding period, before tagging.

## Measure compatibility and performance

Run these commands from the repository root on each release target. Build
`target/release/ncl` from the candidate with `cargo build --locked --release -p ncl`
in the [development environment](src/project/development.md). Set `revision`
to the full commit SHA used for the build and `target` to the Rust target
triple. Run both implementations on the same day and machine for timing.
Both runners currently pin SBCL 2.6.10. If the latest released SBCL differs,
C-5 must update both pins before the 1.0 comparison.

### cl-bench

Select all 64 scored cases from the runner's inventory. The unfiltered runner
also exercises `WALK-LIST/MESS` on NCL, which SBCL disables.

```sh
PYTHONPATH=scripts python3 - "$revision" "$target" <<'PY'
from datetime import date
import subprocess
import sys

from optimization_baseline_constants import BENCHMARKS, DISABLED_BENCHMARK

revision, target = sys.argv[1:]
report = f"conformance/scoreboard/cl-bench-{date.today()}-{revision}-{target}.json"
command = [
    sys.executable, "scripts/optimization_baseline.py",
    "--ncl", "target/release/ncl", "--ncl-revision", revision, "--sbcl", "sbcl",
    "--pairs", "5", "--sbcl-samples", "5", "--output", report,
]
for name in BENCHMARKS:
    if name != DISABLED_BENCHMARK:
        command.extend(["--benchmark", name])
raise SystemExit(subprocess.run(command).returncode)
PY
```

Require `status` to be `passed` and `scores.common_benchmark_count` to be
64 in the JSON. In the Markdown table, record every NCL `default` and SBCL
measurement in seconds for each scored case, excluding warmups. Use the
runner's per-iteration times for samples under 3 ms. In the JSON, check
`scores.ncl_over_sbcl_ratio.default_over_sbcl` for the geometric mean and
`scores.benchmark_ncl_over_sbcl_ratio.default_over_sbcl` for the per-case
ratios against AC-3.

### ANSI test inclusion

Run the pair below for `safety-3`. Repeat with `policy=speed-3-safety-1`
on the same target. Generate a fresh SBCL baseline for each day, target,
and policy. The comparator reads the baseline `.txt` pass-name file and
its adjacent `.tsv` chapter map and `.md` metadata.

```sh
day=$(date +%F)
policy=safety-3
baseline=".cache/conformance/ansi-sbcl-${day}-${revision}-${target}-${policy}"
python3 scripts/ansi_test_inclusion.py baseline \
  --policy "$policy" --source-revision "$revision" \
  --command 'sbcl --script' --output-prefix "$baseline" &&
python3 scripts/ansi_test_inclusion.py compare \
  --policy "$policy" --source-revision "$revision" \
  --command "\"$PWD/target/release/ncl\" --load" --baseline "${baseline}.txt" \
  --format markdown \
  --output "conformance/scoreboard/ansi-${day}-${revision}-${target}-${policy}.md"
```

Retain all three SBCL baseline files with the release evidence.
If either command exits nonzero, stop the release and inspect the
diagnostic and any report written by the runner.

## Prepare and verify a release

1. Choose a version under the policy above. Update the root workspace version in `Cargo.toml` and the package version in `flake.nix`.
2. Move the completed entries from `## [Unreleased]` in `CHANGELOG.md` into a dated `## [x.y.z] - YYYY-MM-DD` section. Add a fresh `## [Unreleased]` section above it. Keep the notes focused on user-visible changes.
3. Run the repository's CI for the candidate and review its evidence against the release decision criteria.
4. Merge the version and changelog update to `main`. Wait for every CI job to succeed on the resulting `main` commit and repeat the release decision check.
5. Fetch the latest `main`. If it has advanced since the commit checked in step 4, repeat the release decision check for the new commit and wait for its CI jobs to succeed. Then confirm the version and changelog section, and create and push a `v<version>` tag at that exact `main` revision:

   ```sh
   jj git fetch --remote origin --branch main
   jj tag set vX.Y.Z -r main@origin
   jj git push --remote origin --tag vX.Y.Z
   ```

   Replace `X.Y.Z` with the version in `Cargo.toml`. The workflow fails if the tag does not match that version or the changelog has no matching section.
6. Open the `Release` workflow run for the tag. Confirm that all four target jobs pass their release build, workspace tests, CLI smoke checks, and checksum verification. Confirm that the GitHub Release contains all four target archives and their `.sha256` files, and that its notes match the corresponding changelog section.

## Dry-run a candidate

The `workflow_dispatch` event runs the release build, workspace tests, and CLI smoke checks on all four W-D12 targets, then uploads one archive and checksum per target without creating a tag or GitHub Release. The targets are `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, and `aarch64-apple-darwin`. GitHub requires the workflow file to exist on the default branch before it can be dispatched, and the candidate branch must already be pushed to GitHub. Authenticate `gh` with an account allowed to dispatch workflows and download their artifacts, then confirm the workflow and branch prerequisites:

```sh
gh auth status
gh workflow run release.yml --ref <candidate-branch>
gh run list --workflow release.yml --branch <candidate-branch> --limit 5
gh run view <run-id>
```

Select the run for the candidate commit, wait for all four build jobs to succeed, and download all four artifacts using that run ID. Verify each artifact's checksums:

```sh
gh run download <run-id> --name ncl-x86_64-unknown-linux-gnu --dir artifacts/linux-x64
gh run download <run-id> --name ncl-aarch64-unknown-linux-gnu --dir artifacts/linux-arm64
gh run download <run-id> --name ncl-x86_64-apple-darwin --dir artifacts/macos-x64
gh run download <run-id> --name ncl-aarch64-apple-darwin --dir artifacts/macos-arm64
(cd artifacts/linux-x64 && shasum -a 256 -c ./*.sha256)
(cd artifacts/linux-arm64 && shasum -a 256 -c ./*.sha256)
(cd artifacts/macos-x64 && shasum -a 256 -c ./*.sha256)
(cd artifacts/macos-arm64 && shasum -a 256 -c ./*.sha256)
```

## Cancel or recover from a failed release

- If a dry-run fails, read the failed job log, fix the source or workflow in a new candidate, then dispatch it again.
- If a tag-triggered run fails before publishing, cancel any remaining jobs and inspect the workflow run and tag. Do not move or reuse the tag. Fix the cause on `main`, complete the release checks, and use a new version and tag.
- [GitHub CLI's `release create` command](https://cli.github.com/manual/gh_release_create) creates a draft while it uploads assets, then publishes it. If an upload or publication fails and the draft remains, inspect it with `gh release view vX.Y.Z`. Delete the draft with `gh release delete vX.Y.Z` if it should not be published; leave the tag in place and use a new version after fixing the cause.
- If an invalid release was published, do not move its tag. Withdraw the release if repository policy permits, document the correction, and publish the fix under a new version after all release checks pass.
