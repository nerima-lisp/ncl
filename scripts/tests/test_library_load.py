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

# Stands in for NCL under `files`: it reads the driver and acts on what a chunk says.
FAKE_FORM_NCL = f"""#!{sys.executable}
import pathlib, re, sys, time
form = sys.argv[2]
if "*features*" in form:
    print("(:NCL :UNIX)")
    sys.exit(0)
driver = pathlib.Path(re.match(r'\\(load "(.*)"\\)$', form)[1]).read_text()
for number, chunk in re.findall(r'@@start (\\d+)~%.*\\n  \\(handler-case \\(load "(.*)"\\)', driver):
    text = pathlib.Path(chunk).read_text()
    print(f"@@start {{number}}", flush=True)
    if "(die)" in text:
        print("fatal: stack overflow", file=sys.stderr, flush=True)
        sys.exit(134)
    if "(hang)" in text:
        time.sleep(30)
    if "(boom" in text:
        print(f"SIMPLE-ERROR: boom\\nin {{text.split()[0]}}\\n@@error {{number}}")
    print(f"@@done {{number}}", flush=True)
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


class Reading(unittest.TestCase):
    def forms(self, text):
        return [text[start:end] for _, start, end in load.read_all(text, None)]

    def test_a_form_keeps_its_prefixes_and_conditionals(self):
        text = ('; (no)\n#| (no) |#\n#+(or a b) (x #\\( ")")\n'
                "#-a #+b '(y |)|)\n#.(z) #2A((1) (2))")
        self.assertEqual(self.forms(text), [
            '#+(or a b) (x #\\( ")")', "#-a #+b '(y |)|)", "#.(z)", "#2A((1) (2))"])

    def test_conditionals_are_applied_when_features_are_given(self):
        values = [value for value, _, _ in load.read_all(
            "(#+a x #-a y #+(and a (not b)) z #+(version>= 9) w)", {"a"})]
        self.assertEqual(values, [["x", "z"]])

    def test_unbalanced_text_is_refused(self):
        for text in ("(a", "a)", '"a'):
            with self.subTest(text=text), self.assertRaises(ValueError):
                list(load.read_all(text, None))


class Files(unittest.TestCase):
    ASD = """(defsystem "lib" :depends-on (:dep (:feature :sbcl "sb-posix") (:version "uiop" "3"))
      :pathname "src/"
      :components ((:static-file "v")
                   (:file "b" :depends-on ("a"))
                   (:file "a")
                   (:file "other" :if-feature :sbcl)
                   #+sbcl (:file "more")
                   (:module "m" :pathname "" :if-feature (:not :sbcl) :components ((:file "c")))))"""

    def setUp(self):
        Runner.setUp(self)
        self.ncl.write_text(FAKE_FORM_NCL, encoding="utf-8")

    pin = Runner.pin
    archive = Runner.archive
    pins = Runner.pins

    def project(self, name, files):
        path = self.root / f"{name}.tar.gz"
        with tarfile.open(path, "w:gz") as tar:
            for member, text in files.items():
                info = tarfile.TarInfo(member)
                info.size = len(text.encode())
                tar.addfile(info, io.BytesIO(text.encode()))
        return self.pin(path)

    def measure(self, sources, dependency="(d)", timeout=3, budget=60):
        pins = self.pins()
        pins["libraries"]["lib"] = self.project("lib", {
            "p/lib.asd": self.ASD,
            **{f"p/src/{name}.lisp": text for name, text in sources.items()}})
        pins["dependencies"]["dep"] = self.project("dep", {
            "q/dep.asd": '(defsystem :dep :components ((:file "d")))', "q/d.lisp": dependency})
        load.fetch(self.cache, pins)
        with contextlib.redirect_stderr(io.StringIO()):
            return load.measure_files(
                self.ncl, self.cache, pins, ["lib", "dep"], timeout, budget)["projects"]

    def test_every_file_is_listed_in_asd_order_with_every_failing_form(self):
        projects = self.measure({"a": "(in-package :p)\n(boom)\n(die)\n(ok)\n(boom 2)",
                                 "b": "(die)", "c": "(ok)"}, dependency="(die)\n(ok)")
        lib = projects["lib"]
        self.assertEqual(lib["unresolved"], ["uiop"])
        self.assertEqual(lib["abandoned"], "")
        self.assertEqual([file["file"] for file in lib["files"]],
                         ["p/src/a.lisp", "p/src/b.lisp", "p/src/c.lisp"])
        a, b, c = lib["files"]
        self.assertEqual([(f["line"], f["form"], f["outcome"]) for f in a["failures"]],
                         [(2, "(boom)", "error"), (3, "(die)", "crash"), (5, "(boom 2)", "error")])
        self.assertIn("SIMPLE-ERROR: boom\nin (in-package", a["failures"][0]["output"])
        self.assertIn("exit 134", a["failures"][1]["output"])
        self.assertIn("fatal: stack overflow", a["failures"][1]["output"])
        self.assertEqual((a["status"], a["loaded"], a["forms"]), ("failed", 2, 5))
        self.assertEqual(b["failures"][0]["outcome"], "crash")
        self.assertEqual((c["status"], c["failures"]), ("passed", []))
        dep = projects["dep"]["files"][0]
        self.assertEqual((dep["file"], dep["loaded"]), ("q/d.lisp", 1))
        self.assertEqual([f["form"] for f in dep["failures"]], ["(die)"])
        json.dumps(projects)

    def test_a_form_that_hangs_is_stopped_and_the_rest_loads(self):
        files = self.measure({"a": "(hang)\n(ok)", "b": "(ok)", "c": "(ok)"}, timeout=1)["lib"]["files"]
        self.assertEqual(files[0]["failures"][0]["outcome"], "timeout")
        self.assertEqual([file["loaded"] for file in files], [1, 1, 1])

    def test_files_past_the_budget_are_listed_as_not_run(self):
        projects = self.measure({"a": "(hang)", "b": "(ok)", "c": "(ok)"}, timeout=30, budget=2)
        self.assertEqual(projects["lib"]["abandoned"], "deadline")
        self.assertEqual([file["status"] for file in projects["lib"]["files"]], ["not-run"] * 3)

    def test_unreadable_and_missing_files_are_failures(self):
        files = self.measure({"a": "(open", "b": "(ok)"})["lib"]["files"]
        self.assertEqual([file["status"] for file in files], ["failed", "passed", "failed"])
        self.assertIn("unbalanced", files[0]["problem"])
        self.assertNotIn(tempfile.gettempdir(), files[2]["problem"])


if __name__ == "__main__":
    unittest.main()
