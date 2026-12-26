#!/usr/bin/env python3
"""Run every TLC configuration, requiring counterexamples for negative models."""

import argparse
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path("specs/tla")
ALIASES = {"code_retire_two_modules": "code_retire", "heap_pages": "heap", "heap_liveness": "heap"}
VIOLATION = re.compile(r"Error: (Invariant .+ is violated|Temporal properties were violated)")


def discover(root):
    positive = sorted(root.glob("*.cfg"))
    negative = sorted((root / "negative").glob("*.cfg"))
    if not positive or not negative:
        raise ValueError("positive and negative TLC configurations are both required")
    cases = []
    for is_negative, configs in ((False, positive), (True, negative)):
        for cfg in configs:
            name = ALIASES.get(cfg.stem, cfg.stem) if not is_negative else cfg.stem
            module = cfg.parent / f"{name}.tla"
            if not module.is_file():
                raise ValueError(f"missing module for {cfg}")
            cases.append((is_negative, cfg, module))
    for directory in (root, root / "negative"):
        for module in directory.glob("*.tla"):
            if not any(case[2] == module for case in cases):
                raise ValueError(f"module without a configuration: {module}")
    cases.sort(key=lambda case: (not case[1].stem.startswith("smoke"), case[0], str(case[1])))
    return cases


def run_case(case, root):
    negative, cfg, module = case
    with tempfile.TemporaryDirectory(prefix="ncl-tlc-") as temporary:
        directory = Path(temporary)
        for source in list(root.glob("*.tla")) + list((root / "negative").glob("*.tla")):
            destination = directory / source.name
            if destination.exists():
                raise ValueError(f"duplicate module name: {source.name}")
            shutil.copyfile(source, destination)
        shutil.copyfile(cfg, directory / cfg.name)
        command = ["tlc", "-workers", "1", "-config", cfg.name, module.name]
        print(f"Running {cfg}: {' '.join(command)}", flush=True)
        start = time.monotonic()
        process = subprocess.Popen(command, cwd=directory, stdout=subprocess.PIPE,
                                   stderr=subprocess.STDOUT, text=True, errors="replace")
        success_text = False
        violation = False
        for line in process.stdout:
            print(line, end="", flush=True)
            success_text |= "No error has been found" in line
            violation |= bool(VIOLATION.search(line))
        status = process.wait()
        print(f"{cfg}: exit={status}, elapsed={time.monotonic() - start:.1f}s", flush=True)
        if negative:
            return status != 0 and violation
        return status == 0 and success_text


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        with tempfile.TemporaryDirectory() as temporary:
            try:
                discover(Path(temporary))
            except ValueError:
                print("empty TLC input rejected")
                return 0
        raise AssertionError("empty TLC input was accepted")
    cases = discover(ROOT)
    for case in cases:
        if not run_case(case, ROOT):
            print(f"TLC did not produce the expected result for {case[1]}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError) as error:
        print(f"TLC check failed: {error}", file=sys.stderr)
        sys.exit(1)
