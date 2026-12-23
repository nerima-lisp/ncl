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
    def test_tests_run_with_pathname_defaults_bound_to_the_sandbox(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            (root / "suite").mkdir()
            (root / "out").mkdir()
            lisp = root / "fake-lisp"
            lisp.write_text(FAKE_LISP.format(python=sys.executable))
            lisp.chmod(0o755)
            tsv = root / "pass.tsv"
            tsv.write_text("chapter\tname\nstreams\tOPEN-STREAM-P.2\n")

            subprocess.run(
                [sys.executable, SCRIPT, "streams", lisp, root / "suite", tsv, root / "out"],
                check=True,
                capture_output=True,
                timeout=60,
            )

            results = json.loads((root / "out" / "streams.json").read_text())
            self.assertEqual(results["OPEN-STREAM-P.2"][0], "PASS")


if __name__ == "__main__":
    unittest.main()
