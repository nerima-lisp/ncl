import itertools
from pathlib import Path
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ansi_test_inclusion as ansi
import conformance_scoreboard as scoreboard


class GateMeasurementTests(unittest.TestCase):
    def test_pin_is_read_by_both_consumers(self):
        path = Path(__file__).resolve().parents[2] / "conformance/sbcl-pin.toml"
        with path.open("rb") as stream:
            pin = tomllib.load(stream)
        self.assertEqual(ansi.SBCL_VERSION, pin["version"])
        self.assertEqual(scoreboard.SBCL_BASELINE_VERSION, "SBCL " + pin["version"])
        for platform in ("linux", "macos"):
            self.assertEqual(len(pin[platform]["sha256"]), 64)

    def test_sbcl_requires_three_passes(self):
        for statuses in itertools.product(("passed", "failed"), repeat=3):
            with self.subTest(statuses=statuses):
                rows = [{"name": "A", "chapter": "c", "status": status} for status in statuses]
                with patch.object(ansi, "_run_test", side_effect=rows):
                    result = ansi._run_test_batch([], Path("."), [("A", "c")], 1, "safety-3", 3, False)
                self.assertEqual(result[0]["status"] == "passed", all(s == "passed" for s in statuses))
                self.assertEqual(len(result[0]["attempts"]), 3)

    def test_ncl_retries_only_initial_failures_and_keeps_failure(self):
        for statuses in itertools.product(("passed", "failed"), repeat=3):
            with self.subTest(statuses=statuses):
                rows = [{"name": "A", "chapter": "c", "status": status} for status in statuses]
                with patch.object(ansi, "_run_test", side_effect=rows) as runner:
                    result = ansi._run_test_batch([], Path("."), [("A", "c")], 1, "safety-3", 3, True)
                self.assertEqual(runner.call_count, 1 if statuses[0] == "passed" else 3)
                self.assertEqual(result[0]["status"], statuses[0])

    def test_scoreboard_excludes_named_test_from_denominator(self):
        tests = [
            {"name": "A", "chapter": "c", "status": "failed"},
            {"name": "B", "chapter": "c", "status": "passed"},
        ]
        comparison = ansi.compare_results(
            {"A": "c", "B": "c"}, {row["name"]: row for row in tests}
        )
        reports = {}
        for policy in scoreboard.ANSI_POLICIES:
            reports[policy] = {
                "status": "complete", "implementation": "ncl", "policy": policy,
                "comparison": comparison, "tests": tests,
                "measured_on": "2026-01-01", "platform": "Linux x86_64",
                "source_commit": "source", "runtime_version": "ncl",
                "baseline_runtime_version": scoreboard.SBCL_BASELINE_VERSION,
            }
        with patch.object(scoreboard, "load_ansi_exclusions", return_value={"A": ("1.2", "reason")}):
            result = scoreboard._ansi_scoreboard(reports, None)
        for item in result["policies"].values():
            self.assertEqual(item["exclusion_count"], 1)
            self.assertEqual(item["comparison"]["expected"], 1)
            self.assertEqual(item["comparison"]["t_ansi_count"], 0)
            self.assertEqual(item["excluded_tests"][0]["name"], "A")

    def test_exclusions_validate_fields_and_duplicates(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "exclusions.tsv"
            path.write_text("A\t1.2\treason\n", encoding="utf-8")
            self.assertEqual(scoreboard.load_ansi_exclusions(path), {"A": ("1.2", "reason")})
            for text in ("A\t1.2\n", "A\t1.2\treason\nA\t1.2\treason\n"):
                path.write_text(text, encoding="utf-8")
                with self.assertRaises(ValueError):
                    scoreboard.load_ansi_exclusions(path)


if __name__ == "__main__":
    unittest.main()
