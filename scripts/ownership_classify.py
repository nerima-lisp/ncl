#!/usr/bin/env python3
"""Map undefined-function scoreboard failures to their owning Rust crates."""
from __future__ import annotations

import argparse
import csv
import json
import re
import sys
from collections.abc import Iterable
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
UNDEFINED_FUNCTION = re.compile(r"The function\s+([^\s]+)\s+is undefined", re.IGNORECASE)


class ClassificationError(Exception):
    pass


def read_owners(paths: Iterable[Path]) -> dict[str, set[str]]:
    owners: dict[str, set[str]] = {}
    files = sorted({file for path in paths for file in ([path] if path.is_file() else path.rglob("ownership.tsv"))})
    if not files:
        raise ClassificationError("no ownership.tsv files found")
    for path in files:
        try:
            with path.open(newline="", encoding="utf-8") as stream:
                reader = csv.DictReader(stream, delimiter="\t", strict=True)
                if not {"symbol", "crate"}.issubset(reader.fieldnames or ()):
                    raise ClassificationError(f"{path}: expected symbol and crate columns")
                for line, row in enumerate(reader, 2):
                    if None in row or not row.get("symbol") or not row.get("crate"):
                        raise ClassificationError(f"{path}:{line}: malformed ownership row")
                    owners.setdefault(row["symbol"].upper(), set()).add(row["crate"])
        except (OSError, csv.Error) as error:
            raise ClassificationError(f"{path}: {error}") from error
    return owners


def symbol_name(value: str) -> str:
    return value.strip("`'\".,:;()[]").rsplit("::", 1)[-1].rsplit(":", 1)[-1].upper()


def scoreboard_failures(data: Any) -> list[tuple[str, str, str, str, str]]:
    if not isinstance(data, dict):
        raise ClassificationError("scoreboard root must be a JSON object")
    failures = []
    ansi = data.get("ansi-test")
    if ansi is not None:
        if not isinstance(ansi, dict) or not isinstance(ansi.get("policies"), dict):
            raise ClassificationError("ansi-test must contain a policies object")
        for policy, result in sorted(ansi["policies"].items()):
            rows = result.get("sbcl_pass_ncl_fail") if isinstance(result, dict) else None
            if not isinstance(rows, list):
                raise ClassificationError(f"ansi-test policy {policy} must contain sbcl_pass_ncl_fail")
            for row in rows:
                if not isinstance(row, dict):
                    raise ClassificationError(f"ansi-test policy {policy} has a malformed failure row")
                message = str(row.get("reason") or row.get("message") or "")
                match = UNDEFINED_FUNCTION.search(message)
                if match:
                    failures.append(("ansi-test", policy, str(row.get("name", "")), str(row.get("chapter", "")), symbol_name(match.group(1))))

    cl_bench = data.get("cl-bench")
    if cl_bench is not None:
        benchmarks = cl_bench.get("benchmarks") if isinstance(cl_bench, dict) else None
        if not isinstance(benchmarks, dict):
            raise ClassificationError("cl-bench must contain a benchmarks object")
        for name, row in sorted(benchmarks.items()):
            if not isinstance(row, dict):
                raise ClassificationError(f"cl-bench benchmark {name} is malformed")
            message = str(row.get("condition") or row.get("error") or row.get("reason") or "")
            match = UNDEFINED_FUNCTION.search(message)
            if match:
                failures.append(("cl-bench", "", name, "", symbol_name(match.group(1))))

    if ansi is None and cl_bench is None:
        raise ClassificationError("scoreboard must contain ansi-test or cl-bench data")
    return failures


def classify(data: Any, owners: dict[str, set[str]]) -> list[tuple[str, str, str, str, str, str]]:
    output = []
    for suite, policy, test, chapter, symbol in scoreboard_failures(data):
        crates = sorted(owners.get(symbol, set()))
        crate = crates[0] if len(crates) == 1 else ("unowned" if not crates else "ambiguous:" + ",".join(crates))
        output.append((suite, policy, test, chapter, symbol, crate))
    return output


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scoreboard", type=Path, help="conformance scoreboard JSON")
    parser.add_argument(
        "--ownership", type=Path, action="append", dest="ownership_paths",
        help="ownership.tsv file or directory (repeatable; defaults to packages/)",
    )
    args = parser.parse_args(argv)
    try:
        with args.scoreboard.open(encoding="utf-8") as stream:
            data = json.load(stream)
        owners = read_owners(args.ownership_paths or [ROOT / "packages"])
        rows = classify(data, owners)
    except (OSError, json.JSONDecodeError, ClassificationError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    writer.writerow(("suite", "policy", "test", "chapter", "function", "crate"))
    writer.writerows(rows)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
