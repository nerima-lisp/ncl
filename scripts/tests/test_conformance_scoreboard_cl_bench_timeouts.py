from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import conformance_scoreboard as scoreboard


ROW = {
    "status": "passed",
    "stage": "finish",
    "times": [0.5],
    "condition": None,
    "wall_time_seconds": 1.0,
}


def report(row):
    return {"status": "passed", "times": [0.5], "benchmarks": {"FIB": row}}


def from_stdout(row):
    return scoreboard.validate_cl_bench_report(report(row))


def from_checkpoint(row):
    records = (
        {"type": "header", "version": 1, "expected": ["FIB"]},
        {"type": "row", "name": "FIB", "benchmark": row},
    )
    with tempfile.TemporaryDirectory() as temporary:
        path = Path(temporary) / "checkpoint.jsonl"
        path.write_text("".join(json.dumps(record) + "\n" for record in records), encoding="utf-8")
        return scoreboard.read_cl_bench_checkpoint(path)[0]


def published_row(validated):
    board = scoreboard.make_scoreboard(
        scoreboard.ProcessResult("passed", 0),
        None,
        scoreboard.ProcessResult("passed", 0),
        None,
        bench_report=validated,
    )
    return board["cl-bench"]["benchmarks"]["FIB"]


class ClBenchTimeoutFieldTests(unittest.TestCase):
    def test_rows_with_and_without_timeout_inputs_reach_the_scoreboard_unchanged(self) -> None:
        rows = (
            ROW,
            {**ROW, "applied_timeout_seconds": 100.0, "sbcl_median_seconds": 2.0},
            {**ROW, "applied_timeout_seconds": 20.0, "sbcl_median_seconds": None},
        )
        for read in (from_stdout, from_checkpoint):
            for row in rows:
                with self.subTest(read=read.__name__, row=row):
                    self.assertEqual(published_row(read(row)), row)

    def test_partial_or_invalid_timeout_inputs_are_rejected(self) -> None:
        both = {**ROW, "applied_timeout_seconds": 20.0, "sbcl_median_seconds": 1.0}
        invalid = [
            {**ROW, "applied_timeout_seconds": 20.0},
            {**ROW, "sbcl_median_seconds": 1.0},
            {**both, "unknown": 1},
            {**both, "applied_timeout_seconds": None},
        ]
        for key in ("applied_timeout_seconds", "sbcl_median_seconds"):
            for value in (0, -1.0, float("nan"), float("inf"), True, "20"):
                invalid.append({**both, key: value})
        for read in (from_stdout, from_checkpoint):
            for row in invalid:
                with self.subTest(read=read.__name__, row=row):
                    with self.assertRaises(ValueError):
                        read(row)


if __name__ == "__main__":
    unittest.main()
