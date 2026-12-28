#!/usr/bin/env python3
"""Compare two NCL builds with a reduced copy of the pinned cl-bench corpus."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


NAMES = (
    "CLOS/simple-instantiate",
    "CLOS/instantiate",
    "CLOS/methodcalls",
    "CLOS/method+after",
    "CLOS/complex-methods",
    "EQL-SPECIALIZED-FIB",
    "GF/symbol-key",
    "GF/symbol-no-key",
    "GF/class-key",
    "GF/class-no-key",
)


def replace_exact(path: Path, old: str, new: str, count: int) -> None:
    text = path.read_text()
    if text.count(old) != count:
        raise ValueError(f"unexpected occurrence count in {path}: {old}")
    path.write_text(text.replace(old, new))


def main() -> int:
    baseline, candidate, corpus, output = map(Path, sys.argv[1:])
    output.mkdir(parents=True, exist_ok=True)
    temporary = output / "work"
    shutil.copytree(corpus, temporary / "corpus")
    shutil.copytree(candidate / "conformance/cl-bench", temporary / "driver")
    source = temporary / "corpus/files/clos.lisp"
    original_hash = hashlib.sha256(source.read_bytes()).hexdigest()
    full = os.environ.get("GF_FULL_LOOPS") == "1"
    iterations = 5000 if full else 5
    fib_input = 30 if full else 20
    replace_exact(source, "(dotimes (i 5000)", f"(dotimes (i {iterations})", 5)
    replace_exact(source, "(eql-fib 30)", f"(eql-fib {fib_input})", 1)
    janderson = temporary / "corpus/files/clos-janderson.lisp"
    janderson_original_hash = hashlib.sha256(janderson.read_bytes()).hexdigest()
    replace_exact(janderson, "(dotimes (i 5000)", f"(dotimes (i {iterations})", 6)
    with source.open("a") as stream:
        stream.write('''
(defun gf-symbol-key ()
  (dotimes (i 50) (make-instance 'a-derived-class :attribute-one "The first attribute"))
  (dotimes (i 50) (make-instance 'a-derived-class :attribute-one "The non-defaulting attribute")))
(defun gf-symbol-no-key ()
  (dotimes (i 50) (make-instance 'a-derived-class))
  (dotimes (i 50) (make-instance 'a-derived-class)))
(defun gf-class-key ()
  (let ((class (find-class 'a-derived-class)))
    (dotimes (i 50) (make-instance class :attribute-one "The first attribute"))
    (dotimes (i 50) (make-instance class :attribute-one "The non-defaulting attribute"))))
(defun gf-class-no-key ()
  (let ((class (find-class 'a-derived-class)))
    (dotimes (i 50) (make-instance class))
    (dotimes (i 50) (make-instance class))))
''')
    registrations = temporary / "corpus/tests.lisp"
    with registrations.open("a") as stream:
        for name, function in (
            ("GF/symbol-key", "gf-symbol-key"),
            ("GF/symbol-no-key", "gf-symbol-no-key"),
            ("GF/class-key", "gf-class-key"),
            ("GF/class-no-key", "gf-class-no-key"),
        ):
            stream.write(f'\n(defbench {function} :short "{name}" :function \'cl-bench.clos::{function} :runs 1)\n')
    supervisor = temporary / "driver/driver_supervisor.py"
    replace_exact(supervisor, "MAX_BENCHMARK_WORKERS = 4", "MAX_BENCHMARK_WORKERS = 1", 1)
    manifest = {
        "corpus_original_sha256": original_hash,
        "corpus_short_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
        "janderson_original_sha256": janderson_original_hash,
        "janderson_short_sha256": hashlib.sha256(janderson.read_bytes()).hexdigest(),
        "loop_iterations": iterations,
        "control_loop_iterations": 50,
        "fib_input": fib_input,
        "child_timeout_seconds": 900 if full else 20,
        "driver_runs": 1,
        "rounds": 3,
        "orders": [["baseline", "candidate"], ["candidate", "baseline"], ["baseline", "candidate"]],
        "names": NAMES,
    }
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    failed = False
    for round_number, order in enumerate(manifest["orders"], 1):
        for variant in order:
            tree = baseline if variant == "baseline" else candidate
            command = [
                sys.executable, str(supervisor), "--engine", "ncl",
                "--runner", str(tree / "target/release/ncl"),
                "--driver", str(temporary / "driver/ncl-driver.lisp"),
                "--cwd", str(temporary / "corpus"), "--runs", "1",
                "--minimum-sample-seconds", "0.000001", "--include-sample-metadata",
                "--child-timeout-seconds", str(manifest["child_timeout_seconds"]),
                *NAMES,
            ]
            environment = os.environ.copy()
            environment.pop("NCL_CL_BENCH_SBCL_RESULTS", None)
            environment.pop("NCL_CL_BENCH_CHECKPOINT", None)
            completed = subprocess.run(command, capture_output=True, text=True, env=environment, check=False)
            label = f"{round_number}-{variant}"
            (output / f"{label}.json").write_text(completed.stdout)
            (output / f"{label}.stderr").write_text(completed.stderr)
            try:
                rows = json.loads(completed.stdout)["benchmarks"]
                for name in NAMES:
                    row = rows[name]
                    print(f"{label}\t{name}\t{row['status']}\t{row['times']}", flush=True)
                    if row["status"] != "passed" or len(row["times"]) != 1:
                        failed = True
            except (ValueError, KeyError, TypeError) as error:
                print(f"{label}: invalid report: {error}", file=sys.stderr, flush=True)
                failed = True
            if completed.returncode != 0:
                print(f"{label}: supervisor exit {completed.returncode}", file=sys.stderr, flush=True)
                failed = True
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
