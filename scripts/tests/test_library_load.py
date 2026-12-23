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
if "ASDF-VERSION" in form:
    print('"3.3.7"')
elif form.endswith(":bad))"):
    print("\\nncl: first\\nncl: second", file=sys.stderr); sys.exit(1)
elif form.endswith(":silent))"):
    sys.exit(3)
elif form.endswith(":slow))"):
    time.sleep(30)
"""


def sides(diff):
    """The old and new text of the hunks of existing files, and every added line."""
    old, new, added, existing = [], [], [], True
    for line in diff.splitlines():
        if line.startswith("--- "):
            existing = line != "--- /dev/null"
        elif line.startswith(("+++ ", "@@")):
            continue
        else:
            if line.startswith("+"):
                added.append(line[1:])
            if existing:
                if not line.startswith("+"):
                    old.append(line[1:])
                if not line.startswith("-"):
                    new.append(line[1:])
    return "\n".join(old), "\n".join(new), "\n".join(added)


def datum_end(text, start):
    """The index after the Lisp datum that begins at or after `start`."""
    index = re.compile(r"[\s'`]*").match(text, start).end()
    if text[index] != "(":
        return re.compile(r"[^\s()]+").match(text, index).end()
    depth = 0
    for token in re.compile(r'"(?:\\.|[^"\\])*"|;[^\n]*|#\\.|[()]').finditer(text, index):
        depth += {"(": 1, ")": -1}.get(token.group(), 0)
        if depth == 0:
            return token.end()
    raise ValueError(f"unbalanced form: {text[index:index + 80]!r}")


def without_ncl(text):
    """Drop what only an NCL reader sees: `#+ncl` data, `ncl` in feature lists."""
    text = re.sub(r'\(:file "[a-z0-9-]+" :if-feature :ncl\)', "", text)
    while (found := re.search(r"#\+ncl\b", text)) is not None:
        text = text[:found.start()] + text[datum_end(text, found.end()):]
    text = re.sub(r" ncl(?=\))", "", text)
    return re.sub(r"#([+-])\(or ([a-z0-9-]+)\)", r"#\1\2", text)


class Stripping(unittest.TestCase):
    def test_ncl_only_additions_are_removed(self):
        self.assertEqual(
            without_ncl("#-(or a ncl) (x)\n#+ncl (f \")\" 'y)\n#+ncl '(g))").split(),
            ["#-a", "(x)", ")"])

    def test_a_change_other_implementations_read_is_kept(self):
        for text in ("(f 2)", "#+(or a ncl) (f 2)", "#+ncl (g) (f 2)"):
            self.assertNotEqual(without_ncl(text).split(), without_ncl("(f 1)").split(), text)


class Pins(unittest.TestCase):
    def test_manifest_matches_gate_inventory_and_readme(self):
        pins = load.manifest()
        self.assertEqual(set(pins["libraries"]), gate.library_names())
        self.assertFalse(set(pins["libraries"]) & set(pins["dependencies"]))
        readme = (HERE / "README.org").read_text(encoding="utf-8")
        for name, pin in pins["libraries"].items():
            row = next(line for line in readme.splitlines() if line.startswith(f"| {name} "))
            self.assertIn(row.split("=")[1], pin["url"], name)
        self.assertIn(pins["asdf"]["sha256"], readme)

    def test_every_patch_is_named_in_the_readme_and_changes_only_ncl_branches(self):
        readme = (HERE / "README.org").read_text(encoding="utf-8")
        pins = load.manifest()
        for name, pin in [("asdf", pins["asdf"]), *pins["libraries"].items()]:
            if "patch" not in pin:
                continue
            self.assertIn(f"={pin['patch']['path']}=", readme, name)
            diff = (ROOT / pin["patch"]["path"]).read_text(encoding="utf-8")
            old, new, added = sides(diff)
            self.assertEqual("".join(without_ncl(new).split()), "".join(without_ncl(old).split()), name)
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
