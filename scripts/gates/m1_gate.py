#!/usr/bin/env python3
"""Evaluate the M1 conformance gate."""

import argparse
import json
import math
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LONG_RUNNING_CL_BENCH = {
    "walk-list/seq",
    "clos/instantiate",
    "clos/methodcalls",
    "clos/method+after",
    "clos/complex-methods",
    "clos/simple-instantiate",
    "stak",
    "mrg32k3a",
    "eql-specialized-fib",
}
POLICIES = ("safety-3", "speed-3-safety-1")
PLATFORMS = {"Linux x86_64": "G1-1"}


def read_json(path):
    with path.open(encoding="utf-8") as stream:
        value = json.load(stream)
    if not isinstance(value, dict):
        raise ValueError("expected a JSON object")
    return value


def library_names():
    text = (ROOT / "conformance/libraries/README.org").read_text(encoding="utf-8")
    names = set(re.findall(r"^\| ([a-z][a-z0-9-]*)\s+\| =[^=]+=\s+\|", text, re.MULTILINE))
    directories = {p.name for p in (ROOT / "conformance/libraries").iterdir() if p.is_dir()}
    names |= directories
    if len(names) != 14:
        raise ValueError(f"library inventory has {len(names)} names, expected 14")
    return names


def number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value) and value >= 0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scoreboard", action="append", type=Path, required=True)
    parser.add_argument("--scoreboard-run-id", action="append", default=[])
    parser.add_argument("--scoreboard-artifact-id", action="append", default=[])
    parser.add_argument("--libraries", type=Path, required=True)
    parser.add_argument("--nightly-commit", required=True)
    parser.add_argument("--record", type=Path)
    args = parser.parse_args()
    checks = {name: {"pass": True, "counts": {}, "errors": []} for name in ("G1-1", "G1-3", "G1-4", "G1-5")}

    def fail(name, message):
        checks[name]["pass"] = False
        checks[name]["errors"].append(message)

    try:
        pin = tomllib.loads((ROOT / "conformance/sbcl-pin.toml").read_text(encoding="utf-8"))["version"]
    except (OSError, ValueError, KeyError) as error:
        pin = None
        fail("G1-1", f"SBCL pin: {error}")

    boards = {}
    inputs = []
    for index, path in enumerate(args.scoreboard):
        entry = {"path": str(path), "run_id": args.scoreboard_run_id[index] if index < len(args.scoreboard_run_id) else None, "artifact_id": args.scoreboard_artifact_id[index] if index < len(args.scoreboard_artifact_id) else None}
        inputs.append(entry)
        try:
            board = read_json(path)
            entry["run"] = board.get("run")
            ansi = board["ansi-test"]
            platform = ansi["platform"]
            if platform not in PLATFORMS or platform in boards:
                raise ValueError(f"unknown or duplicate platform {platform!r}")
            boards[platform] = board
        except (OSError, ValueError, KeyError, TypeError) as error:
            for name in ("G1-1", "G1-3"):
                fail(name, f"scoreboard {path}: {error}")
    if len(args.scoreboard) != 1:
        for name in ("G1-1", "G1-3"):
            fail(name, "exactly one scoreboard required")
    for platform, name in PLATFORMS.items():
        if platform not in boards:
            fail(name, f"missing {platform} scoreboard")
            fail("G1-3", f"missing {platform} scoreboard")
            continue
        board = boards[platform]
        if not isinstance(board.get("run"), dict) or board["run"].get("commit_sha") != args.nightly_commit:
            fail(name, "scoreboard commit differs from target")
            fail("G1-3", f"{platform}: scoreboard commit differs from target")
        try:
            ansi = board["ansi-test"]
            if ansi["sbcl_version"] != f"SBCL {pin}":
                fail(name, "SBCL version differs from pin")
            if set(ansi["policies"]) != set(POLICIES):
                raise ValueError("missing or extra ANSI policy")
            for policy in POLICIES:
                row = ansi["policies"][policy]
                missing = row["sbcl_pass_ncl_fail"]
                if type(row["passed"]) is not int or row["passed"] < 1:
                    fail(name, f"{policy}: no passing ANSI tests")
                errors = row["harness_error"]
                if not isinstance(missing, list) or type(errors) is not int or errors < 0:
                    raise ValueError(f"invalid {policy} counts")
                if missing or errors:
                    fail(name, f"{policy}: sbcl_pass_ncl_fail={len(missing)}, harness_error={errors}")
                excluded = row["exclusion_count"]
                if type(excluded) is not int or excluded < 0:
                    raise ValueError(f"invalid {policy} exclusion count")
                checks[name]["counts"][policy] = {"sbcl_pass_ncl_fail": len(missing), "harness_error": errors, "excluded": excluded}
        except (KeyError, TypeError, ValueError) as error:
            fail(name, f"ANSI input missing or invalid: {error}")
        try:
            cases = board["cl-bench"]["benchmarks"]
            if not isinstance(cases, dict):
                raise ValueError("benchmarks must be an object")
            cases = {key: value for key, value in cases.items() if key != "WALK-LIST/MESS"}
            checks["G1-3"]["counts"][platform] = {"total": len(cases), "passed": sum(isinstance(v, dict) and v.get("status") == "passed" for v in cases.values())}
            inventory = (ROOT / "conformance/baselines/cl-bench-sbcl-2.6.0.org").read_text(encoding="utf-8")
            expected = set(re.findall(r"^\| ([^|]+?)\s+\| [0-9]", inventory, re.MULTILINE))
            if len(expected) != 64 or set(cases) != expected:
                fail("G1-3", f"{platform}: benchmark names missing={sorted(expected - cases.keys())}, extra={sorted(cases.keys() - expected)}")
            for case, row in cases.items():
                if not isinstance(row, dict) or row.get("status") != "passed":
                    fail("G1-3", f"{platform} {case}: not passed")
                    continue
                if "applied_timeout_seconds" not in row or "sbcl_median_seconds" not in row:
                    fail("G1-3", f"{platform} {case}: missing timeout input")
                    continue
                timeout, median = row["applied_timeout_seconds"], row["sbcl_median_seconds"]
                minimum_timeout = 1800 if case.casefold() in LONG_RUNNING_CL_BENCH else 20
                if not number(timeout) or timeout == 0 or (median is not None and not number(median)) or timeout > max(minimum_timeout, (median or 0) * 50):
                    fail("G1-3", f"{platform} {case}: invalid timeout")
        except (OSError, KeyError, TypeError, ValueError) as error:
            fail("G1-3", f"{platform}: benchmark input missing or invalid: {error}")
    try:
        libs = read_json(args.libraries)
        expected = library_names()
        rows = libs["libraries"]
        if not isinstance(rows, dict) or not libs["commit"] or not libs["run_id"]:
            raise ValueError("missing library results identity")
        if libs["commit"] != args.nightly_commit:
            raise ValueError("library commit differs from target")
        missing, extra = expected - rows.keys(), rows.keys() - expected
        passed = sum(isinstance(row, dict) and row.get("status") == "passed" for row in rows.values())
        checks["G1-4"]["counts"] = {"total": len(rows), "passed": passed}
        if missing or extra or passed != 14:
            fail("G1-4", f"missing={sorted(missing)}, extra={sorted(extra)}, passed={passed}")
    except (OSError, ValueError, KeyError, TypeError) as error:
        libs = {}
        fail("G1-4", f"library input missing or invalid: {error}")
    runs = []
    try:
        subprocess.run(["git", "cat-file", "-e", f"{args.nightly_commit}^{{commit}}"], cwd=ROOT, check=True, capture_output=True)
        result = subprocess.run(["gh", "run", "list", "--workflow", "nightly.yml", "--branch", "main", "--limit", "1000", "--json", "databaseId,headSha,conclusion,event"], cwd=ROOT, check=True, capture_output=True, text=True)
        for run in json.loads(result.stdout):
            if run["event"] != "schedule":
                continue
            ancestor = subprocess.run(["git", "merge-base", "--is-ancestor", run["headSha"], args.nightly_commit], cwd=ROOT, capture_output=True)
            if ancestor.returncode == 0:
                runs.append(run)
                if len(runs) == 3:
                    break
            elif ancestor.returncode != 1:
                raise ValueError(f"cannot verify ancestor {run['headSha']}")
        checks["G1-5"]["counts"] = {"selected": len(runs), "success": sum(run["conclusion"] == "success" for run in runs)}
        if len(runs) != 3 or any(run["conclusion"] != "success" for run in runs):
            fail("G1-5", "three successful ancestor schedule runs required")
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
        fail("G1-5", f"nightly input failed: {error}")
    for name, result in checks.items():
        exclusions = ''
        if name == 'G1-1' and result['counts']:
            exclusions = '; exclusions ' + ', '.join(f"{p}={v['excluded']}" for p, v in result['counts'].items())
        if not result['pass']:
            print(f"{name}: FAIL: {'; '.join(result['errors'])}{exclusions}")
        elif exclusions:
            print(f"{name}: PASS{exclusions}")
    passed = all(result["pass"] for result in checks.values())
    record = {"result": "pass" if passed else "fail", "commit": args.nightly_commit, "scoreboards": inputs, "libraries": {"path": str(args.libraries), "run_id": libs.get("run_id")}, "nightly_runs": runs, "checks": checks}
    if args.record:
        try:
            args.record.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
        except OSError as error:
            print(f"record: {error}", file=sys.stderr)
            return 1
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
