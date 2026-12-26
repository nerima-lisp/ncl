#!/usr/bin/env python3
"""Check that changed protocol sources have their matching TLA+ update."""

import argparse
import subprocess
import sys
from pathlib import Path, PurePosixPath

MAP = "specs/tla/protocol-map.tsv"
HEADER = "protocol\tsource\tspec\tpolicy"
POLICIES = {"required", "exempt-until-m3"}


def parse_map(text):
    lines = text.splitlines()
    if not lines or lines[0] != HEADER:
        raise ValueError("invalid protocol map header")
    rows = []
    for number, line in enumerate(lines[1:], 2):
        fields = line.split("\t")
        if len(fields) != 4 or not all(fields):
            raise ValueError(f"invalid protocol map line {number}")
        protocol, source, spec, policy = fields
        for path in (source, spec):
            parsed = PurePosixPath(path)
            if parsed.is_absolute() or str(parsed) != path or ".." in parsed.parts:
                raise ValueError(f"invalid path on line {number}")
        if not source.startswith("packages/") or not source.endswith(".rs"):
            raise ValueError(f"invalid source on line {number}")
        if not spec.startswith("specs/tla/") or not spec.endswith(".tla"):
            raise ValueError(f"invalid spec on line {number}")
        if policy not in POLICIES:
            raise ValueError(f"invalid policy on line {number}")
        row = (protocol, source, spec, policy)
        if row in rows:
            raise ValueError(f"duplicate row on line {number}")
        rows.append(row)
    if not rows:
        raise ValueError("empty protocol map")
    return rows


def violations(rows, changed, exists):
    return sorted({
        f"{source} changed without updating {spec} ({protocol})"
        for protocol, source, spec, policy in rows
        if policy == "required" and source in changed
        and (spec not in changed or not exists(spec))
    })


def git(*args):
    return subprocess.run(["git", *args], check=True, stdout=subprocess.PIPE).stdout


def self_test():
    row = ("code", "packages/a.rs", "specs/tla/a.tla", "required")
    exempt = ("thread", "packages/b.rs", "specs/tla/b.tla", "exempt-until-m3")
    existing = lambda path: path == row[2]
    assert not violations([row, exempt], set(), existing)
    assert violations([row], {row[1]}, existing)
    assert not violations([row], {row[1], row[2]}, existing)
    assert violations([row], {row[1], row[2]}, lambda _: False)
    assert not violations([exempt], {exempt[1]}, existing)
    assert parse_map(HEADER + "\n" + "\t".join(row) + "\n") == [row]
    for bad in ("", HEADER, HEADER + "\nx\ty\tz\tinvalid"):
        try:
            parse_map(bad)
        except ValueError:
            continue
        raise AssertionError("malformed map accepted")
    print("protocol map self-test passed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    if not args.base:
        parser.error("--base is required")
    git("rev-parse", "--verify", f"{args.base}^{{commit}}")
    rows = parse_map(Path(MAP).read_text(encoding="utf-8"))
    if git("ls-tree", "-z", args.base, "--", MAP):
        rows += parse_map(git("show", f"{args.base}:{MAP}").decode("utf-8"))
    changed = set(git("diff", "--name-only", "-z", "--no-renames", f"{args.base}...HEAD", "--").decode("utf-8", "surrogateescape").split("\0"))
    errors = violations(rows, changed, lambda path: Path(path).is_file())
    for error in errors:
        print(error, file=sys.stderr)
    return bool(errors)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, UnicodeError, ValueError, subprocess.CalledProcessError) as error:
        print(f"protocol map check failed: {error}", file=sys.stderr)
        sys.exit(1)
