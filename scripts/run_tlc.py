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
EXPECTED = re.compile(r"^\s*\\\*\s*EXPECT:\s*(INVARIANT|PROPERTY)\s+([A-Za-z_][A-Za-z_0-9]*)\s*$", re.MULTILINE)
SECTION = re.compile(r"^\s*(INVARIANTS?|PROPERTIES|PROPERTY|SPECIFICATION|INIT|NEXT|CONSTANTS?|CONSTRAINTS?|ACTION_CONSTRAINTS?|SYMMETRY|CHECK_DEADLOCK|VIEW|ALIAS|POSTCONDITION)\b(.*)$")
NAME = re.compile(r"[A-Za-z_][A-Za-z_0-9]*")
DISTINCT = re.compile(r"\b([\d,]+) distinct states found,\s*0 states left on queue\.")


def properties(text):
    text = re.sub(r"\(\*.*?\*\)", "", text, flags=re.DOTALL)
    result = {"INVARIANT": [], "PROPERTY": []}
    section = None
    for line in text.splitlines():
        line = line.split("\\*", 1)[0]
        match = SECTION.match(line)
        if match:
            keyword, line = match.groups()
            section = ("INVARIANT" if keyword in {"INVARIANT", "INVARIANTS"}
                       else "PROPERTY" if keyword in {"PROPERTY", "PROPERTIES"} else None)
        if section:
            result[section].extend(NAME.findall(line))
    return result


def validate_config(cfg, negative):
    text = cfg.read_text(encoding="utf-8")
    declared = properties(text)
    if not any(declared.values()):
        raise ValueError(f"no invariant or property in {cfg}")
    if not negative:
        return None
    expected = EXPECTED.findall(text)
    if len(expected) != 1:
        raise ValueError(f"exactly one EXPECT is required in {cfg}")
    kind, name = expected[0]
    if name not in declared[kind]:
        raise ValueError(f"expected {kind} {name} is not declared in {cfg}")
    if kind == "PROPERTY" and declared[kind] != [name]:
        raise ValueError(f"temporal negative must have exactly one property in {cfg}")
    return kind, name


def discover(root):
    positive = sorted(root.glob("*.cfg"))
    negative = sorted((root / "negative").glob("*.cfg"))
    if not positive or not negative:
        raise ValueError("positive and negative TLC configurations are both required")
    cases = []
    for is_negative, configs in ((False, positive), (True, negative)):
        for cfg in configs:
            validate_config(cfg, is_negative)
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
    expected = validate_config(cfg, negative)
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
        distinct = 0
        for line in process.stdout:
            print(line, end="", flush=True)
            success_text |= "No error has been found" in line
            match = DISTINCT.search(line)
            if match:
                distinct = int(match.group(1).replace(",", ""))
            if expected:
                kind, name = expected
                if kind == "INVARIANT":
                    violation |= bool(re.search(rf"^Error: Invariant {re.escape(name)} is violated(?:\.| by the initial state:)", line))
                else:
                    violation |= line.strip() == "Error: Temporal properties were violated."
        status = process.wait()
        print(f"{cfg}: exit={status}, elapsed={time.monotonic() - start:.1f}s", flush=True)
        if negative:
            return status == (12 if expected[0] == "INVARIANT" else 13) and violation
        return status == 0 and success_text and distinct > 0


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
