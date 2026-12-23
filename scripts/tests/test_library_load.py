"""Tests of conformance/libraries/load.py."""

import contextlib
import hashlib
import importlib.util
import io
import json
import pathlib
import re
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
HERE = ROOT / "conformance/libraries"


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    loaded = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(loaded)
    return loaded


# m1_gate counts every directory under conformance/libraries as a library, so
# importing the runner must not leave a __pycache__ there.
previous, sys.dont_write_bytecode = sys.dont_write_bytecode, True
load = module("library_load", HERE / "load.py")
sys.dont_write_bytecode = previous
gate = module("m1_gate", ROOT / "scripts/gates/m1_gate.py")

FAKE_NCL = f"""#!{sys.executable}
import os, sys, time
form = sys.argv[2]
assert os.environ["CL_SOURCE_REGISTRY"].endswith(":ignore-inherited-configuration)")
if "unsupported-check" in form:
    if ":usocket)" in form:
        print("unsupported-check: function SOCKET-CONNECT-INTERNAL is undefined")
    elif ":cffi)" in form:
        print("returned" if "foreign-alloc" in form else "unsupported-check: CFFI does not support it")
    else:
        print("unsupported-check: some other error")
elif "ASDF-VERSION" in form:
    print('"3.3.7"')
elif form.endswith(":bad))"):
    print("\\nncl: first\\nncl: second", file=sys.stderr); sys.exit(1)
elif form.endswith(":silent))"):
    sys.exit(3)
elif form.endswith(":slow))"):
    time.sleep(30)
"""


class Pins(unittest.TestCase):
    def test_manifest_matches_gate_inventory_and_readme(self):
        pins = load.manifest()
        self.assertEqual(set(pins["libraries"]), gate.library_names())
        self.assertFalse(set(pins["libraries"]) & set(pins["dependencies"]))
        self.assertLessEqual(set(load.UNSUPPORTED), set(pins["libraries"]))
        readme = (HERE / "README.org").read_text(encoding="utf-8")
        for name, pin in pins["libraries"].items():
            row = next(line for line in readme.splitlines() if line.startswith(f"| {name} "))
            self.assertIn(row.split("=")[1], pin["url"], name)
        self.assertIn(pins["asdf"]["sha256"], readme)

    def test_every_patch_is_named_in_the_readme_and_changes_only_ncl_branches(self):
        readme = (HERE / "README.org").read_text(encoding="utf-8")
        for name, pin in load.manifest()["libraries"].items():
            if "patch" not in pin:
                continue
            self.assertIn(f"={pin['patch']['path']}=", readme, name)
            lines = (ROOT / pin["patch"]["path"]).read_text(encoding="utf-8").splitlines()
            existing = "\n".join(lines).split("--- /dev/null")[0].splitlines()
            removed = "".join(l[1:] for l in existing if l.startswith("-") and not l.startswith("---"))
            added = "".join(l[1:] for l in existing if l.startswith("+") and not l.startswith("+++"))
            without_ncl = re.sub(r'#\+ncl :[a-z-]+|\(:file "[a-z-]+" :if-feature :ncl\)| ncl(?=\))', "", added)
            self.assertEqual("".join(without_ncl.split()), "".join(removed.split()), name)
            for path, file in pin["patch"]["files"].items():
                if file["before"] is None:
                    component = f'(:file "{pathlib.Path(path).stem}" :if-feature :ncl)'
                    self.assertIn(component, added, path)


class Runner(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = pathlib.Path(scratch.name)
        self.cache = self.root / "cache"
        self.ncl = self.root / "ncl"
        self.ncl.write_text(FAKE_NCL, encoding="utf-8")
        self.ncl.chmod(0o755)

    def pin(self, path):
        return {"url": path.as_uri(), "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}

    def archive(self, name, member="pkg/a.lisp"):
        path = self.root / f"{name}.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            info = tarfile.TarInfo(member)
            tar.addfile(info, io.BytesIO())
        return self.pin(path)

    def pins(self, *names, dependencies=()):
        asdf = self.root / "asdf.lisp"
        asdf.write_text(";; asdf\n", encoding="utf-8")
        return {"asdf": {"version": "3.3.7", **self.pin(asdf)},
                "libraries": {name: self.archive(name) for name in names},
                "dependencies": {name: self.archive(name) for name in dependencies}}

    def patched(self, member="pkg/a.lisp", before=b"(a)\n", after=b"(a)\n(b)\n", pinned="pkg/a.lisp"):
        """Pins for one library holding `before`, with a patch that appends `(b)`."""
        path = self.root / "lib.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            info = tarfile.TarInfo(member)
            info.size = len(b"(a)\n")
            tar.addfile(info, io.BytesIO(b"(a)\n"))
        diff = self.root / "ncl.patch"
        diff.write_text(f"--- a/{member}\n+++ b/{member}\n@@ -1 +1,2 @@\n (a)\n+(b)\n", encoding="utf-8")
        pins = self.pins()
        pins["libraries"]["lib"] = {**self.pin(path), "patch": {"path": str(diff), "files": {pinned: {
            "before": hashlib.sha256(before).hexdigest(), "after": hashlib.sha256(after).hexdigest()}}}}
        load.fetch(self.cache, pins)
        tree = self.root / "tree"
        tree.mkdir()
        return pins, tree

    def test_patch_is_applied_to_the_unpacked_source(self):
        pins, tree = self.patched()
        load.unpack(self.cache, pins, tree)
        self.assertEqual((tree / "lib/pkg/a.lisp").read_bytes(), b"(a)\n(b)\n")

    def test_patch_rejects_a_source_that_differs_from_its_pin(self):
        pins, tree = self.patched(before=b"other")
        with self.assertRaisesRegex(ValueError, "differs from pinned"):
            load.unpack(self.cache, pins, tree)
        self.assertEqual((tree / "lib/pkg/a.lisp").read_bytes(), b"(a)\n")

    def test_patch_rejects_a_result_that_differs_from_its_pin(self):
        pins, tree = self.patched(after=b"other")
        with self.assertRaisesRegex(ValueError, "differs from pinned"):
            load.unpack(self.cache, pins, tree)

    def test_patch_does_not_overwrite_a_file_it_is_pinned_to_add(self):
        pins, tree = self.patched()
        pins["libraries"]["lib"]["patch"]["files"]["pkg/a.lisp"]["before"] = None
        with self.assertRaisesRegex(ValueError, "exists"):
            load.unpack(self.cache, pins, tree)
        self.assertEqual((tree / "lib/pkg/a.lisp").read_bytes(), b"(a)\n")

    def test_patch_rejects_an_unpinned_file(self):
        pins, tree = self.patched(pinned="pkg/b.lisp")
        with self.assertRaisesRegex(ValueError, "changes"):
            load.unpack(self.cache, pins, tree)
        self.assertEqual((tree / "lib/pkg/a.lisp").read_bytes(), b"(a)\n")

    def test_records_each_outcome(self):
        pins = self.pins("good", "bad", "silent", "slow")
        load.fetch(self.cache, pins)
        with contextlib.redirect_stderr(io.StringIO()):
            results = load.measure(self.ncl, self.cache, pins, list(pins["libraries"]), 3)
        self.assertEqual(results["asdf"], {"status": "passed", "detail": ""})
        self.assertEqual(results["libraries"], {
            "good": {"status": "passed", "detail": ""},
            "bad": {"status": "failed", "detail": "ncl: first"},
            "silent": {"status": "failed", "detail": "exit 3"},
            "slow": {"status": "failed", "detail": "timeout after 3 s"},
        })
        json.dumps(results)

    def test_wrong_asdf_version_fails(self):
        pins = self.pins()
        pins["asdf"]["version"] = "9.9.9"
        load.fetch(self.cache, pins)
        results = load.measure(self.ncl, self.cache, pins, [], 3)
        self.assertEqual(results["asdf"]["status"], "failed")

    def test_run_requires_fetch(self):
        with self.assertRaisesRegex(ValueError, "fetch"):
            load.measure(self.ncl, self.cache, self.pins("good"), ["good"], 3)

    def test_dependencies_are_fetched_and_registered_but_not_measured(self):
        pins = self.pins("good", dependencies=["dep"])
        load.fetch(self.cache, pins)
        with tempfile.TemporaryDirectory() as tree:
            _, registry = load.unpack(self.cache, pins, pathlib.Path(tree))
            self.assertEqual([path.name for path in registry], ["good", "dep"])
            self.assertTrue(all((path / "pkg/a.lisp").is_file() for path in registry))
        with contextlib.redirect_stderr(io.StringIO()):
            results = load.measure(self.ncl, self.cache, pins, list(pins["libraries"]), 3)
        self.assertEqual(list(results["libraries"]), ["good"])

    def test_unsupported_operations_must_signal_the_expected_error(self):
        pins = self.pins("usocket", "cffi", "static-vectors")
        load.fetch(self.cache, pins)
        with contextlib.redirect_stderr(io.StringIO()):
            results = load.check_unsupported(
                self.ncl, self.cache, pins, list(pins["libraries"]), 3)
        self.assertEqual(results["usocket"], {"status": "passed", "detail": ""})
        self.assertEqual(results["cffi"]["status"], "failed")
        self.assertEqual(results["cffi"]["detail"], "(cffi:foreign-alloc :int): returned")
        self.assertEqual(results["static-vectors"]["status"], "failed")
        self.assertIn("some other error", results["static-vectors"]["detail"])

    def test_a_library_that_does_not_load_is_not_reported_as_unsupported(self):
        pins = self.pins("bad")
        load.fetch(self.cache, pins)
        with mock.patch.dict(load.UNSUPPORTED, {"bad": [("(f)", "")]}), \
                contextlib.redirect_stderr(io.StringIO()):
            results = load.check_unsupported(self.ncl, self.cache, pins, ["bad"], 3)
        self.assertEqual(results["bad"], {"status": "failed", "detail": "not loaded: ncl: first"})

    def test_changed_download_is_rejected(self):
        pins = self.pins("good")
        pins["libraries"]["good"]["sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "differs from pinned"):
            load.fetch(self.cache, pins)
        self.assertFalse(load.archive_path(self.cache, "good", pins["libraries"]["good"]).exists())

    def test_tampered_cache_is_rejected_by_fetch_and_run(self):
        pins = self.pins("good", dependencies=["dep"])
        for target in (load.asdf_path(self.cache, pins),
                       load.archive_path(self.cache, "good", pins["libraries"]["good"]),
                       load.archive_path(self.cache, "dep", pins["dependencies"]["dep"])):
            with self.subTest(target=target.name):
                load.fetch(self.cache, pins)
                target.write_bytes(target.read_bytes() + b"tampered")
                with self.assertRaisesRegex(ValueError, "differs from pinned"):
                    load.fetch(self.cache, pins)
                with self.assertRaisesRegex(ValueError, "differs from pinned"):
                    load.measure(self.ncl, self.cache, pins, ["good"], 3)
                target.unlink()

    def test_archive_cannot_write_outside_its_tree(self):
        pins = self.pins()
        pins["libraries"]["evil"] = self.archive("evil", "../../escaped")
        load.fetch(self.cache, pins)
        tree = self.root / "tree"
        tree.mkdir()
        with self.assertRaises(tarfile.TarError):
            load.unpack(self.cache, pins, tree)
        self.assertFalse((self.root / "escaped").exists())


if __name__ == "__main__":
    unittest.main()
