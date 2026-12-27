import contextlib
import io
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts import check_protocol_map, run_tlc


class FakeTLC:
    def __init__(self, output, status):
        self.stdout = iter(output.splitlines(keepends=True))
        self.status = status

    def wait(self):
        return self.status


class TLCChecks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / "negative").mkdir()
        self.cfg = self.root / "test.cfg"
        self.module = self.root / "test.tla"
        self.module.write_text("---- MODULE test ----\n====\n")

    def run_case(self, config, output, status=0, negative=False):
        self.cfg.write_text(config)
        with patch.object(run_tlc.subprocess, "Popen", return_value=FakeTLC(output, status)):
            with contextlib.redirect_stdout(io.StringIO()):
                return run_tlc.run_case((negative, self.cfg, self.module), self.root)

    def test_p1_and_p3_zero_distinct_states_are_rejected(self):
        output = "Model checking completed. No error has been found.\n0 states generated, 0 distinct states found, 0 states left on queue.\n"
        for config in ("INVARIANT Bad\n", "INVARIANT Bad\nCONSTRAINT None\n"):
            with self.subTest(config=config):
                self.assertFalse(self.run_case(config, output))

    def test_p2_missing_property_is_rejected(self):
        self.cfg.write_text("SPECIFICATION Spec\nCONSTANT Limit = 0\n")
        with self.assertRaises(ValueError):
            run_tlc.validate_config(self.cfg, False)

    def test_p5_wrong_invariant_and_wrong_exit_are_rejected(self):
        config = "\\* EXPECT: INVARIANT Intended\nINVARIANTS TypeOK Intended\n"
        self.assertFalse(self.run_case(config, "Error: Invariant TypeOK is violated.\n", 12, True))
        self.assertFalse(self.run_case(config, "Error: Invariant Intended is violated.\n", 1, True))
        self.assertTrue(self.run_case(config, "Error: Invariant Intended is violated.\n", 12, True))

    def test_temporal_negative_requires_unique_expected_property(self):
        config = "\\* EXPECT: PROPERTY Progress\nPROPERTY Progress\n"
        self.assertTrue(self.run_case(config, "Error: Temporal properties were violated.\n", 13, True))
        self.cfg.write_text(config + "PROPERTY Other\n")
        with self.assertRaises(ValueError):
            run_tlc.validate_config(self.cfg, True)

    def test_positive_requires_nonzero_states(self):
        output = "Model checking completed. No error has been found.\n3 states generated, 2 distinct states found, 0 states left on queue.\n"
        self.assertTrue(self.run_case("INVARIANT Safe\n", output))


class ProtocolMapChecks(unittest.TestCase):
    def test_m5_changed_source_without_spec_is_rejected(self):
        root = Path(__file__).resolve().parents[2]
        rows = check_protocol_map.parse_map((root / check_protocol_map.MAP).read_text())
        errors = check_protocol_map.violations(
            rows, {"packages/sys/src/code/retire.rs"}, lambda path: (root / path).is_file()
        )
        self.assertTrue(errors)


@unittest.skipUnless(shutil.which("tlc"), "TLC not available")
class TLCIntegration(unittest.TestCase):
    def test_p1_p3_and_p5_real_models_are_rejected(self):
        body = "VARIABLE v\nInit == {init}\nNext == v' = v + 1\nSpec == Init /\\ [][Next]_v\nBad == v < 1\nNone == v > 100\nIntended == v >= 0\nTypeOK == v = 0\n"
        cases = (
            ("P1", "v = 0 /\\ FALSE", "INVARIANT Bad\n", False),
            ("P3", "v = 0", "INVARIANT Bad\nCONSTRAINT None\n", False),
            ("P5", "v = 0", "\\* EXPECT: INVARIANT Intended\nINVARIANTS TypeOK Intended\n", True),
        )
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "negative").mkdir()
            module = root / "probe.tla"
            cfg = root / "probe.cfg"
            for name, init, config, negative in cases:
                with self.subTest(name=name):
                    module.write_text("---- MODULE probe ----\nEXTENDS Naturals\n" + body.format(init=init) + "====\n")
                    cfg.write_text("SPECIFICATION Spec\n" + config + "CHECK_DEADLOCK FALSE\n")
                    self.assertFalse(run_tlc.run_case((negative, cfg, module), root))


if __name__ == "__main__":
    unittest.main()
