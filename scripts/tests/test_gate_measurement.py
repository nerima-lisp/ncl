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

    def test_baseline_runs_each_test_three_times(self):
        calls = {"A": 0, "B": 0}

        def run_test(command, source, name, chapter, timeout, policy):
            calls[name] += 1
            status = "failed" if name == "A" and calls[name] == 2 else "passed"
            return {"name": name, "chapter": chapter, "status": status}

        inventory = {
            "sources": {"A": "a", "B": "b"}, "disabled": set(),
            "begun": {"inventoried"}, "done": {"inventoried"}, "results": {},
        }
        with tempfile.TemporaryDirectory() as directory:
            with patch.object(ansi, "_run_process", return_value=("process", "", "", 0)) as process, \
                 patch.object(ansi, "_parse_records", return_value=inventory), \
                 patch.object(ansi, "_chapter_for_source", return_value="c"), \
                 patch.object(ansi, "_run_test", side_effect=run_test), \
                 patch.object(ansi, "_runtime_version", return_value="test"):
                report = ansi.measure_baseline(
                    ["sbcl"], Path(directory), 60, source_revision="revision",
                )
        results = {row["name"]: row["status"] for row in report["tests"]}
        self.assertNotEqual(results["A"], "passed")
        self.assertEqual(results["B"], "passed")
        self.assertEqual(calls, {"A": 3, "B": 3})
        self.assertEqual(process.call_args.kwargs["timeout"], 900.0)

    def test_source_timeout_is_independent_of_test_timeout(self):
        args = [
            "baseline", "--policy", "safety-3", "--source-revision", "revision",
            "--command", "sbcl", "--timeout", "60", "--source-timeout", "123",
        ]
        with patch.object(ansi, "_load_source", side_effect=ValueError("stop")) as load, \
             patch("sys.stderr"):
            with self.assertRaises(SystemExit):
                ansi.main(args)
        self.assertEqual(load.call_args.args[1], 123)

    def test_measure_ncl_retries_only_failed_tests(self):
        calls = {"A": 0, "B": 0}

        def run_test(command, source, name, chapter, timeout, policy):
            calls[name] += 1
            status = "failed" if name == "A" and calls[name] == 1 else "passed"
            return {"name": name, "chapter": chapter, "status": status}

        with tempfile.TemporaryDirectory() as directory:
            with patch.object(ansi, "_run_test", side_effect=run_test), \
                 patch.object(ansi, "_runtime_version", return_value="test"):
                report = ansi.measure_tests(
                    ["ncl"], Path(directory), {"A": "c", "B": "c"}, 60,
                    "ncl", source_revision="revision",
                )
        self.assertEqual(calls, {"A": 3, "B": 1})
        self.assertEqual({row["name"]: row["status"] for row in report["tests"]},
                         {"A": "failed", "B": "passed"})

    def test_ncl_attempt_count_never_changes_a_verdict(self):
        for statuses in itertools.product(("passed", "failed", "harness_error"), repeat=3):
            verdicts = {}
            for attempts in (1, 3):
                rows = [{"name": "A", "chapter": "c", "status": status} for status in statuses]
                with tempfile.TemporaryDirectory() as directory, \
                     patch.object(ansi, "_run_test", side_effect=rows) as runner, \
                     patch.object(ansi, "_runtime_version", return_value="test"):
                    report = ansi.measure_tests(
                        ["ncl"], Path(directory), {"A": "c"}, 60, "ncl",
                        source_revision="revision", ncl_attempts=attempts,
                    )
                self.assertEqual(runner.call_count, 1 if statuses[0] == "passed" else attempts)
                verdicts[attempts] = report["tests"][0]["status"]
            with self.subTest(statuses=statuses):
                self.assertEqual(verdicts, {1: statuses[0], 3: statuses[0]})

    def test_ncl_attempt_count_must_be_positive(self):
        with self.assertRaisesRegex(ValueError, "attempts"):
            ansi.measure_tests(["ncl"], Path("."), {}, 60, "ncl",
                               source_revision="revision", ncl_attempts=0)

    def test_scoreboard_excludes_named_test_from_denominator(self):
        tests = [
            {"name": "A", "chapter": "c", "status": "passed"},
            {"name": "B", "chapter": "c", "status": "failed"},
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
            self.assertEqual(item["passed"], 0)
            self.assertEqual(item["comparison"]["t_ansi_count"], 1)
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
