import importlib.util
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).parents[1] / "ownership_classify.py"
spec = importlib.util.spec_from_file_location("ownership_classify", SCRIPT)
classifier = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(classifier)


class OwnershipClassifyTests(unittest.TestCase):
    def test_maps_undefined_function_to_owner_crate(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ownership = root / "ownership.tsv"
            ownership.write_text(
                "package\tsymbol\tkind\tcrate\nCOMMON-LISP\tFROB\tfunction\tncl-object\n",
                encoding="utf-8",
            )
            rows = classifier.classify(
                {
                    "ansi-test": {
                        "policies": {
                            "safety-3": {
                                "sbcl_pass_ncl_fail": [
                                    {
                                        "name": "FROB-1",
                                        "chapter": "03",
                                        "reason": "The function COMMON-LISP:FROB is undefined",
                                    }
                                ]
                            }
                        }
                    }
                },
                classifier.read_owners([ownership]),
            )
        self.assertEqual(rows, [("ansi-test", "safety-3", "FROB-1", "03", "FROB", "ncl-object")])

    def test_marks_missing_and_conflicting_owners(self):
        data = {
            "ansi-test": {
                "policies": {
                    "safety-3": {
                        "sbcl_pass_ncl_fail": [
                            {"reason": "The function UNKNOWN is undefined"},
                            {"reason": "The function SHARED is undefined"},
                        ]
                    }
                }
            }
        }
        rows = classifier.classify(data, {"SHARED": {"ncl-object", "ncl-runtime"}})
        self.assertEqual([row[-1] for row in rows], ["unowned", "ambiguous:ncl-object,ncl-runtime"])

    def test_maps_cl_bench_undefined_function_to_owner_crate(self):
        rows = classifier.classify(
            {
                "cl-bench": {
                    "benchmarks": {
                        "FFT": {
                            "status": "failed",
                            "condition": "The function FIXNUM is undefined.",
                        }
                    }
                }
            },
            {"FIXNUM": {"ncl-numbers"}},
        )
        self.assertEqual(rows, [("cl-bench", "", "FFT", "", "FIXNUM", "ncl-numbers")])

    def test_rejects_unexpected_scoreboard_shape(self):
        with self.assertRaises(classifier.ClassificationError):
            classifier.scoreboard_failures({"other": {}})


if __name__ == "__main__":
    unittest.main()
