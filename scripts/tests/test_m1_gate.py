import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = Path(__file__).parent / "fixtures/m1_gate"
GATE = ROOT / "scripts/gates/m1_gate.py"


class M1GateTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.tmp = Path(self.directory.name)
        self.data = json.loads((FIXTURES / "pass.json").read_text())
        self.data["scoreboards"] = self.data["scoreboards"][:1]
        self.sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        self.data["libraries"]["commit"] = self.sha
        for board in self.data["scoreboards"]:
            board["run"]["commit_sha"] = self.sha
        self.runs = [{"databaseId": i, "headSha": self.sha, "event": "schedule", "conclusion": "success"} for i in range(3)]
        self.gh = self.tmp / "gh"
        self.gh.write_text("#!/bin/sh\ncat \"$M1_TEST_RUNS\"\n")
        self.gh.chmod(0o755)

    def run_gate(self, data=None, runs=None):
        data = data or self.data
        files = []
        for i, board in enumerate(data["scoreboards"]):
            path = self.tmp / f"board{i}.json"
            path.write_text(json.dumps(board))
            files.extend(["--scoreboard", str(path)])
        libs = self.tmp / "libraries.json"
        libs.write_text(json.dumps(data["libraries"]))
        runs_path = self.tmp / "runs.json"
        runs_path.write_text(json.dumps(self.runs if runs is None else runs))
        record = self.tmp / "record.json"
        env = dict(os.environ, PATH=f"{self.tmp}:{os.environ['PATH']}", M1_TEST_RUNS=str(runs_path))
        result = subprocess.run(["python3", str(GATE), *files, "--scoreboard-run-id", "123", "--scoreboard-artifact-id", "11", "--libraries", str(libs), "--nightly-commit", self.sha, "--record", str(record)], cwd=ROOT, env=env, capture_output=True, text=True)
        self.assertTrue(record.exists(), result.stderr)
        saved = json.loads(record.read_text())
        self.assertEqual(saved["result"], "pass" if result.returncode == 0 else "fail")
        return result, saved

    def test_pass_and_record(self):
        result, saved = self.run_gate()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(len(saved["nightly_runs"]), 3)
        self.assertEqual(saved["scoreboards"][0]["artifact_id"], "11")
        self.assertEqual(saved["scoreboards"][0]["run_id"], "123")
        self.assertEqual(saved["libraries"]["run_id"], 456)
        self.assertEqual(saved["checks"]["G1-3"]["counts"]["Linux x86_64"]["total"], 64)
        self.assertEqual(saved["checks"]["G1-4"]["counts"]["passed"], 14)

    def test_each_gate_failure_fixture(self):
        for index in (1, 3, 4, 5):
            with self.subTest(gate=index):
                data = json.loads((FIXTURES / f"g1-{index}-fail.json").read_text())
                data["scoreboards"] = data["scoreboards"][:1]
                data["libraries"]["commit"] = self.sha
                for board in data["scoreboards"]:
                    board["run"]["commit_sha"] = self.sha
                runs = copy.deepcopy(self.runs)
                if index == 5:
                    runs[0]["conclusion"] = data["nightly_conclusion"]
                result, saved = self.run_gate(data, runs)
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn(f"G1-{index}: FAIL", result.stdout)
                self.assertEqual([name for name, check in saved["checks"].items() if not check["pass"]], [f"G1-{index}"])

    def test_duplicate_scoreboard_fails(self):
        data = copy.deepcopy(self.data)
        data["scoreboards"].append(copy.deepcopy(data["scoreboards"][0]))
        result, saved = self.run_gate(data)
        self.assertEqual(result.returncode, 1)
        self.assertFalse(saved["checks"]["G1-1"]["pass"])
        self.assertFalse(saved["checks"]["G1-3"]["pass"])

    def test_scoreboard_commit_mismatch(self):
        data = copy.deepcopy(self.data)
        data["scoreboards"][0]["run"]["commit_sha"] = "0" * 40
        result, saved = self.run_gate(data)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertEqual([name for name, check in saved["checks"].items() if not check["pass"]], ["G1-1", "G1-3"])
        self.assertIn("scoreboard commit differs from target", result.stdout)

    def test_libraries_commit_mismatch(self):
        data = copy.deepcopy(self.data)
        data["libraries"]["commit"] = "0" * 40
        result, saved = self.run_gate(data)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertEqual([name for name, check in saved["checks"].items() if not check["pass"]], ["G1-4"])
        self.assertIn("library commit differs from target", result.stdout)

    def test_nightly_uses_latest_three_scheduled_runs(self):
        dispatch = dict(self.runs[0], databaseId=10, event="workflow_dispatch", conclusion="failure")
        fourth = dict(self.runs[0], databaseId=11, conclusion="failure")
        cases = (
            ("ignore_dispatch", [dispatch, *self.runs], 0, [0, 1, 2]),
            ("ignore_fourth", [*self.runs, fourth], 0, [0, 1, 2]),
            ("latest_failure", [dict(self.runs[0], conclusion="failure"), *self.runs[1:], dict(fourth, conclusion="success")], 1, [0, 1, 2]),
        )
        for name, runs, exit_code, selected in cases:
            with self.subTest(case=name):
                result, saved = self.run_gate(runs=runs)
                self.assertEqual(result.returncode, exit_code, result.stdout)
                self.assertEqual([run["databaseId"] for run in saved["nightly_runs"]], selected)
                self.assertEqual(saved["checks"]["G1-5"]["pass"], exit_code == 0)

    def test_original_artifact_fails(self):
        data = copy.deepcopy(self.data)
        data["scoreboards"][0] = json.loads((FIXTURES / "scoreboard-2026-12-07.json").read_text())
        self.sha = data["scoreboards"][0]["run"]["commit_sha"]
        data["libraries"]["commit"] = self.sha
        runs = [dict(run, headSha=self.sha) for run in self.runs]
        result, _ = self.run_gate(data, runs)
        self.assertEqual(result.returncode, 1)
        self.assertIn("G1-1: FAIL", result.stdout)
        self.assertIn("harness_error=21735", result.stdout)
        self.assertIn("G1-3: FAIL", result.stdout)
        self.assertIn("missing timeout input", result.stdout)

    def test_failed_inputs(self):
        for case in ("platform", "version", "missing", "bench", "libraries", "nightly"):
            with self.subTest(case=case):
                data = copy.deepcopy(self.data)
                runs = copy.deepcopy(self.runs)
                board = data["scoreboards"][0]
                if case == "platform":
                    board["ansi-test"]["platform"] = "wrong"
                elif case == "version":
                    board["ansi-test"]["sbcl_version"] = "SBCL 0"
                elif case == "missing":
                    del next(iter(board["cl-bench"]["benchmarks"].values()))["applied_timeout_seconds"]
                elif case == "bench":
                    next(iter(board["cl-bench"]["benchmarks"].values()))["status"] = "failed"
                elif case == "libraries":
                    data["libraries"]["libraries"].pop("babel")
                else:
                    runs = []
                result, _ = self.run_gate(data, runs)
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn({"platform":"G1-1", "version":"G1-1", "missing":"G1-3", "bench":"G1-3", "libraries":"G1-4", "nightly":"G1-5"}[case] + ": FAIL", result.stdout)

    def test_unknown_benchmark_does_not_replace_required_case(self):
        data = copy.deepcopy(self.data)
        cases = data["scoreboards"][0]["cl-bench"]["benchmarks"]
        cases["NOT-A-BENCHMARK"] = cases.pop("FIB")
        result, _ = self.run_gate(data)
        self.assertEqual(result.returncode, 1)
        self.assertIn("G1-3: FAIL", result.stdout)
        self.assertIn("FIB", result.stdout)
        self.assertIn("NOT-A-BENCHMARK", result.stdout)

    def test_timeout_boundary(self):
        for median, timeout, expected in ((None, 20, 0), (None, 21, 1), (1, 50, 0), (1, 51, 1), (0.1, 20, 0)):
            with self.subTest(median=median, timeout=timeout):
                data = copy.deepcopy(self.data)
                row = next(iter(data["scoreboards"][0]["cl-bench"]["benchmarks"].values()))
                row.update(sbcl_median_seconds=median, applied_timeout_seconds=timeout)
                result, _ = self.run_gate(data)
                self.assertEqual(result.returncode, expected, result.stdout)

    def test_nine_long_benchmarks_accept_1800_seconds(self):
        long_names = {
            "WALK-LIST/SEQ", "CLOS/instantiate", "CLOS/methodcalls",
            "CLOS/method+after", "CLOS/complex-methods", "CLOS/simple-instantiate",
            "STAK", "MRG32K3A", "EQL-SPECIALIZED-FIB",
        }
        data = copy.deepcopy(self.data)
        cases = data["scoreboards"][0]["cl-bench"]["benchmarks"]
        for name in long_names:
            cases[name].update(status="passed", sbcl_median_seconds=None, applied_timeout_seconds=1800)
        result, _ = self.run_gate(data)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_non_long_benchmark_exceeding_its_limit_fails(self):
        data = copy.deepcopy(self.data)
        cases = data["scoreboards"][0]["cl-bench"]["benchmarks"]
        long_names = {
            "WALK-LIST/SEQ", "CLOS/instantiate", "CLOS/methodcalls",
            "CLOS/method+after", "CLOS/complex-methods", "CLOS/simple-instantiate",
            "STAK", "MRG32K3A", "EQL-SPECIALIZED-FIB",
        }
        non_long_names = set(cases) - long_names - {"WALK-LIST/MESS"}
        for name in non_long_names:
            cases[name].update(
                status="passed", sbcl_median_seconds=None, applied_timeout_seconds=21
            )
        result, _ = self.run_gate(data)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("G1-3: FAIL", result.stdout)
        self.assertIn("FIB: invalid timeout", result.stdout)
        for name in non_long_names:
            with self.subTest(name=name):
                self.assertIn(f"{name}: invalid timeout", result.stdout)

    def test_non_long_benchmark_timeout_fails_even_with_a_large_allowance(self):
        data = copy.deepcopy(self.data)
        row = data["scoreboards"][0]["cl-bench"]["benchmarks"]["FIB"]
        row.update(status="timeout", sbcl_median_seconds=None, applied_timeout_seconds=20)
        result, _ = self.run_gate(data)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("G1-3: FAIL", result.stdout)
        self.assertIn("FIB: not passed", result.stdout)

    def test_p21_retries(self):
        sys.path.insert(0, str(ROOT / "scripts"))
        self.addCleanup(sys.path.remove, str(ROOT / "scripts"))
        import ansi_test_inclusion as ansi
        fixtures = json.loads((FIXTURES / "p21.json").read_text())
        for name, fixture in fixtures.items():
            with self.subTest(name=name):
                attempts = [{"name": "CASE", "chapter": "test", "status": status} for status in fixture["attempts"]]
                with mock.patch.object(ansi, "_run_test", side_effect=attempts):
                    rows = ansi._run_test_batch([], self.tmp, [("CASE", "test")], 1, "safety-3", 3, name.startswith("ncl"))
                if name.startswith("sbcl"):
                    self.assertEqual(rows[0]["status"] == "passed", fixture["included"])
                else:
                    self.assertEqual(rows[0]["status"], fixture["status"])
                    data = copy.deepcopy(self.data)
                    data["scoreboards"][0]["ansi-test"]["policies"]["safety-3"]["sbcl_pass_ncl_fail"] = rows
                    result, _ = self.run_gate(data)
                    self.assertIn("G1-1: FAIL", result.stdout)

    def test_nonancestor_runs(self):
        root = subprocess.check_output(["git", "rev-list", "--max-parents=0", "HEAD"], cwd=ROOT, text=True).splitlines()[0]
        runs = [dict(run, headSha=self.sha) for run in self.runs]
        result = subprocess.run(["git", "merge-base", "--is-ancestor", self.sha, root], cwd=ROOT)
        self.assertEqual(result.returncode, 1)
        self.sha = root
        self.data["libraries"]["commit"] = root
        result, _ = self.run_gate(runs=runs)
        self.assertEqual(result.returncode, 1)
        self.assertIn("G1-5: FAIL", result.stdout)
