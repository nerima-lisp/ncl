import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "chapter_run.py"
# Stands in for the measured Lisp: it passes the test only when the driver runs
# it the way ansi-test's DO-TESTS does, with defaults bound to the sandbox.
FAKE_LISP = """#!{python}
import sys
driver = open(sys.argv[2]).read()
bound = "(let ((*default-pathname-defaults* regression-test::*sandbox-path*))"
verdict = "PASS" if bound in driver else "FAIL"
print("@@LOADED")
print("@@BEGIN OPEN-STREAM-P.2")
print("@@END " + verdict)
"""


class ChapterRunTests(unittest.TestCase):
    def measure(self, *arguments):
        """Measure one test and return the process, its results and its driver."""
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            (root / "suite").mkdir()
            (root / "out").mkdir()
            lisp = root / "fake-lisp"
            lisp.write_text(FAKE_LISP.format(python=sys.executable))
            lisp.chmod(0o755)
            tsv = root / "pass.tsv"
            tsv.write_text("chapter\tname\nstreams\tOPEN-STREAM-P.2\n")

            process = subprocess.run(
                [sys.executable, SCRIPT, "streams", lisp, root / "suite", tsv, root / "out", *arguments],
                capture_output=True,
                text=True,
                timeout=60,
            )

            results = {path.name: json.loads(path.read_text()) for path in (root / "out").glob("*.json")}
            drivers = [path.read_text() for path in (root / "out").glob("driver-*.lsp")]
            return process, results, drivers

    def test_tests_run_with_pathname_defaults_bound_to_the_sandbox(self):
        process, results, _ = self.measure()

        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(results["streams.json"]["OPEN-STREAM-P.2"][0], "PASS")

    def test_the_policy_is_safety_3_unless_another_is_named(self):
        for arguments in ((), ("safety-3",)):
            with self.subTest(arguments=arguments):
                process, results, [driver] = self.measure(*arguments)

                self.assertEqual(process.returncode, 0, process.stderr)
                self.assertTrue(driver.startswith("(declaim (optimize (safety 3)))\n"))
                self.assertEqual(list(results), ["streams.json"])
                self.assertIn("policy safety-3\n", process.stdout)

    def test_a_named_policy_reaches_the_driver_the_results_and_the_log(self):
        process, results, [driver] = self.measure("speed-3-safety-1")

        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertTrue(driver.startswith("(declaim (optimize (speed 3) (safety 1)))\n"))
        self.assertNotIn("(safety 3)", driver)
        self.assertEqual(list(results), ["streams-speed-3-safety-1.json"])
        self.assertIn("policy speed-3-safety-1\n", process.stdout)
        self.assertIn("streams selected 1 ran 1 ", process.stdout)

    def test_an_unknown_policy_is_rejected_before_anything_runs(self):
        process, results, drivers = self.measure("speed-3")

        self.assertNotEqual(process.returncode, 0)
        self.assertIn("unknown policy", process.stderr)
        self.assertEqual((results, drivers), ({}, []))


if __name__ == "__main__":
    unittest.main()
