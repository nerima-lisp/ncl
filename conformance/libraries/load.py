#!/usr/bin/env python3
"""Fetch the pinned ASDF and libraries, and record which of them NCL can load.

`fetch` needs the network. `run` writes the JSON that scripts/gates/m1_gate.py
reads; a library that fails to load is a recorded result, not a runner error.
`unsupported` fails unless each listed library loads and then signals the
expected error for every operation NCL cannot perform.
"""

import argparse
import hashlib
import io
import json
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

MANIFEST = pathlib.Path(__file__).with_name("sources.json")
ROOT = MANIFEST.resolve().parents[2]

MARKER = "unsupported-check: "
# Per library: (form, text the signalled condition must print).
UNSUPPORTED = {
    "cffi": [(form, "does not support") for form in (
        '(cffi:foreign-funcall "getpid" :int)',
        "(cffi:foreign-alloc :int)",
        '(cffi:load-foreign-library "libc.so.6")',
        '(cffi:foreign-symbol-pointer "getpid")',
        "(cffi:defcallback probe :int () 0)",
        "(cffi:with-pointer-to-vector-data (p (cffi:make-shareable-byte-vector 1)) p)",
    )],
    "static-vectors": [(form, "not supported") for form in (
        "(static-vectors:make-static-vector 8)",
        "(static-vectors:static-vector-pointer (make-array 1))",
        "(static-vectors:free-static-vector (make-array 1))",
    )],
    # usocket is not patched: the error is the undefined backend function.
    "usocket": [('(usocket:socket-connect "127.0.0.1" 1)', "SOCKET-CONNECT-INTERNAL")],
}


def manifest():
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


def verified(path, sha256):
    """Return the bytes of a fetched file, refusing any that differ from the pin."""
    data = path.read_bytes()
    actual = hashlib.sha256(data).hexdigest()
    if actual != sha256:
        raise ValueError(f"{path}: sha256 {actual} differs from pinned {sha256}")
    return data


def download(url, sha256, target):
    if not target.exists():
        request = urllib.request.Request(url, headers={"User-Agent": "library-load-runner"})
        partial = target.with_name(target.name + ".partial")
        with urllib.request.urlopen(request, timeout=120) as response:
            partial.write_bytes(response.read())
        verified(partial, sha256)
        partial.replace(target)
    verified(target, sha256)


def asdf_path(cache, pins):
    return cache / f"asdf-{pins['asdf']['sha256']}.lisp"


def archive_path(cache, name, pin):
    return cache / f"{name}-{pin['sha256']}.tar.gz"


def archives(pins):
    return {**pins["libraries"], **pins["dependencies"]}


def fetch(cache, pins):
    cache.mkdir(parents=True, exist_ok=True)
    download(pins["asdf"]["url"], pins["asdf"]["sha256"], asdf_path(cache, pins))
    for name, pin in archives(pins).items():
        download(pin["url"], pin["sha256"], archive_path(cache, name, pin))


def apply_patch(tree, patch):
    """Apply one pinned patch, refusing any file that differs before or after it."""
    diff = str(ROOT / patch["path"])

    def git_apply(*options):
        return subprocess.run(["git", "apply", *options, diff], cwd=tree, capture_output=True,
                              text=True, check=True).stdout

    touched = {line.split("\t", 2)[2] for line in git_apply("--numstat").splitlines()}
    if touched != set(patch["files"]):
        raise ValueError(f"{diff}: changes {sorted(touched)}, pinned {sorted(patch['files'])}")
    for name, pin in patch["files"].items():
        if pin["before"] is not None:
            verified(tree / name, pin["before"])
        elif (tree / name).exists():
            raise ValueError(f"{tree / name}: exists, pinned as added by {diff}")
    git_apply()
    for name, pin in patch["files"].items():
        verified(tree / name, pin["after"])


def unpack(cache, pins, tree):
    """Fill the empty directory `tree` from the cache, checking every pin again."""
    needed = [asdf_path(cache, pins), *(archive_path(cache, n, p) for n, p in archives(pins).items())]
    missing = [str(path) for path in needed if not path.exists()]
    if missing:
        raise ValueError(f"run `fetch` first; missing {missing[0]}")
    asdf = tree / "asdf.lisp"
    asdf.write_bytes(verified(needed[0], pins["asdf"]["sha256"]))
    registry = []
    for name, pin in archives(pins).items():
        data = verified(archive_path(cache, name, pin), pin["sha256"])
        with tarfile.open(fileobj=io.BytesIO(data)) as tar:
            tar.extractall(tree / name, filter="data")
        if "patch" in pin:
            apply_patch(tree / name, pin["patch"])
        registry.append(tree / name)
    return asdf, registry


def lisp_string(path):
    return '"' + str(path).replace("\\", "\\\\").replace('"', '\\"') + '"'


def first_line(*streams):
    for stream in streams:
        for line in stream.decode("utf-8", "replace").splitlines():
            if line.strip():
                return line.strip()[:500]
    return ""


def evaluate(ncl, form, registry, timeout):
    """Run one form in a fresh NCL with a private home and a minimal environment."""
    with tempfile.TemporaryDirectory() as home:
        env = {
            "PATH": os.environ.get("PATH", os.defpath),
            "HOME": home,
            "XDG_CACHE_HOME": f"{home}/cache",
            "CL_SOURCE_REGISTRY": "(:source-registry "
            + " ".join(f"(:tree {lisp_string(f'{path}/')})" for path in registry)
            + " :ignore-inherited-configuration)",
        }
        try:
            done = subprocess.run([str(ncl), "--eval", form], cwd=home, env=env, capture_output=True,
                                  stdin=subprocess.DEVNULL, timeout=timeout, check=False)
        except subprocess.TimeoutExpired:
            return {"status": "failed", "detail": f"timeout after {timeout} s"}, ""
    output = done.stdout.decode("utf-8", "replace").strip()
    if done.returncode == 0:
        return {"status": "passed", "detail": ""}, output
    detail = first_line(done.stderr, done.stdout) or f"exit {done.returncode}"
    return {"status": "failed", "detail": detail}, output


def measure(ncl, cache, pins, names, timeout):
    with tempfile.TemporaryDirectory() as tree:
        asdf, registry = unpack(cache, pins, pathlib.Path(tree))
        return load_all(ncl, asdf, registry, pins["asdf"]["version"], names, timeout)


def load_all(ncl, asdf, registry, expected_version, names, timeout):
    # The whole --eval form is read before LOAD creates the ASDF package, so
    # ASDF symbols are looked up at run time instead of written as asdf:name.
    load = f"(load {lisp_string(asdf)})"
    version, output = evaluate(
        ncl, f'(progn {load} (funcall (find-symbol "ASDF-VERSION" "ASDF")))', registry, timeout)
    if version["status"] == "passed" and expected_version not in output:
        version = {"status": "failed", "detail": f"asdf-version printed {output[:200]!r}"}
    libraries = {}
    for name in names:
        form = f'(progn {load} (funcall (find-symbol "LOAD-SYSTEM" "ASDF") :{name}))'
        libraries[name], _ = evaluate(ncl, form, registry, timeout)
        print(f"{name}: {libraries[name]['status']} {libraries[name]['detail']}", file=sys.stderr)
    return {"asdf": version, "libraries": libraries}


def check_library(ncl, load, registry, name, timeout):
    system = f'{load} (funcall (find-symbol "LOAD-SYSTEM" "ASDF") :{name})'
    loaded, _ = evaluate(ncl, f"(progn {system})", registry, timeout)
    if loaded["status"] != "passed":
        return {"status": "failed", "detail": f"not loaded: {loaded['detail']}"}
    wrong = []
    for probe, expected in UNSUPPORTED[name]:
        # The probe is read outside HANDLER-CASE, so that a symbol the library
        # does not export fails the check instead of counting as its error.
        form = (f"(progn {system} (let ((probe (read-from-string {lisp_string(probe)})))"
                ' (handler-case (progn (eval probe) (write-line "returned"))'
                " (error (condition) (write-line (concatenate (quote string)"
                f" {lisp_string(MARKER)} (princ-to-string condition)))))))")
        result, output = evaluate(ncl, form, registry, timeout)
        signalled = MARKER in output and expected in output.split(MARKER, 1)[1]
        if result["status"] != "passed" or not signalled:
            wrong.append(f"{probe}: {result['detail'] or output[-200:]}")
    return {"status": "failed" if wrong else "passed", "detail": "; ".join(wrong)}


def check_unsupported(ncl, cache, pins, names, timeout):
    with tempfile.TemporaryDirectory() as tree:
        asdf, registry = unpack(cache, pins, pathlib.Path(tree))
        load = f"(load {lisp_string(asdf)})"
        results = {}
        for name in names:
            results[name] = check_library(ncl, load, registry, name, timeout)
            print(f"{name}: {results[name]['status']} {results[name]['detail']}", file=sys.stderr)
        return results


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("fetch", "run", "unsupported"):
        commands.add_parser(command).add_argument("--cache", type=pathlib.Path, required=True)
    check = commands.choices["unsupported"]
    check.add_argument("--ncl", type=pathlib.Path, required=True)
    check.add_argument("--timeout", type=int, default=300, help="seconds per NCL process")
    run = commands.choices["run"]
    run.add_argument("--ncl", type=pathlib.Path, required=True)
    run.add_argument("--commit", required=True)
    run.add_argument("--run-id", required=True)
    run.add_argument("--output", type=pathlib.Path, required=True)
    run.add_argument("--timeout", type=int, default=300, help="seconds per NCL process")
    run.add_argument("libraries", nargs="*", help="default: every pinned library")
    args = parser.parse_args(argv)
    pins = manifest()
    cache = args.cache.resolve()
    if args.command == "fetch":
        fetch(cache, pins)
        return 0
    if args.command == "unsupported":
        results = check_unsupported(args.ncl.resolve(strict=True), cache, pins,
                                    list(UNSUPPORTED), args.timeout)
        return int(any(result["status"] != "passed" for result in results.values()))
    unknown = sorted(set(args.libraries) - set(pins["libraries"]))
    if unknown:
        parser.error(f"unknown libraries: {unknown}")
    results = measure(args.ncl.resolve(strict=True), cache, pins,
                      args.libraries or list(pins["libraries"]), args.timeout)
    args.output.write_text(
        json.dumps({"commit": args.commit, "run_id": args.run_id, **results}, indent=2) + "\n",
        encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
