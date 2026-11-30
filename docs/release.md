# Release process

## Version policy

NCL uses `0.y.z` versions until maintainers record a declaration that the command-line and language interfaces are stable in the [project decisions](src/project/decisions.md). Increase `y` for a feature release or an incompatible change. Increase `z` for fixes that preserve documented behavior. After `1.0.0`, use the usual Semantic Versioning rules: major for incompatible changes, minor for compatible features, and patch for compatible fixes.

Keep the version in the root `[workspace.package]` section of `Cargo.toml` and the package version in `flake.nix` equal. Tag releases as `v<version>`. Never move or reuse a tag after pushing it.

## Release decision

Do not tag a release until all of these conditions hold for the same `main` commit:

- Every job in the latest run of [CI](../.github/workflows/ci.yml) for that commit succeeds. The [Conformance scoreboard](../.github/workflows/scoreboard.yml) is a scheduled or manual measurement, not a CI or release gate; retain its run ID and JSON artifact as optional evidence when available.
- The CI coverage report reaches the workspace-wide 95% region goal. CI reports this figure even when it is below the goal; the local command and optional threshold are documented in [development.md](src/project/development.md#rust-coverage).
- A Markdown `cl-bench` table contains results for the 64 measured cases, excluding `WALK-LIST/MESS`, with three measurements each from NCL and the latest SBCL per case on the same day and machine. Use the report procedure in [Conformance data](../conformance/README.md#paired-optimization-baseline) and its three NCL `default` runs and three SBCL runs to fill a table with the benchmark name and six times in seconds. Keep the raw JSON report beside the table in `conformance/scoreboard/`, and include the date and commit SHA in both filenames. Meet AC-3 and apply D-34's per-iteration normalization for sub-3 ms cases. See the [project acceptance criteria](src/project/wave-plan.md#project-acceptance-criteria).
- A per-test `ansi-test` inclusion report records the result for each test in the same-day baseline from the latest SBCL. Save the Markdown comparison under `conformance/scoreboard/` with the date and commit SHA in its filename. A passing scoreboard still requires the candidate-specific report. For 1.0, collect a comparison on every target with each of `--policy safety-3` and `--policy speed-3-safety-1`. See the report procedure in [Conformance data](../conformance/README.md#ansi-test-inclusion-comparison).

Use the linked conformance examples for the report steps and supply the required policy for each ANSI run. Before collecting 1.0 evidence, verify that the benchmark and ANSI runners' SBCL pins match the latest released SBCL. C-5 owns updating the pins when they differ.

The ANSI comparison must complete, and every test passed by the matching SBCL baseline must pass under NCL. A failure, timeout, harness error, or unexecuted test blocks the release. For 1.0, record all [AC-1–AC-16 results](src/project/wave-plan.md#project-acceptance-criteria), including the completed 24-hour soak and dogfooding period, before tagging.

## Prepare and verify a release

1. Choose a version under the policy above. Update the root workspace version in `Cargo.toml` and the package version in `flake.nix`.
2. Move the completed entries from `## [Unreleased]` in `CHANGELOG.md` into a dated `## [x.y.z] - YYYY-MM-DD` section. Add a fresh `## [Unreleased]` section above it. Keep the notes focused on user-visible changes.
3. Run the repository's CI and review the evidence against the release decision criteria. The Conformance scoreboard is optional measurement context and its status does not gate release. Redirect the ANSI comparison's Markdown output to its evidence file. Its exit status 1 means at least one SBCL-passing test failed, timed out, encountered a harness error, or remained unexecuted; inspect the report to identify each result. Confirm that required evidence refers to the same `main` commit.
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
