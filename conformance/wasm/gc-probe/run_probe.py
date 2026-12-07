#!/usr/bin/env python3
import hashlib
import json
import os
from pathlib import Path
import platform
import shlex
import subprocess

logs = Path("logs")
logs.mkdir(exist_ok=True)
results = {}

def run(name, argv, expected_exit=0, expected_out=None, expected_error=None):
    result = subprocess.run(argv, capture_output=True, text=True, timeout=12)
    (logs / f"{name}.stdout").write_text(result.stdout)
    (logs / f"{name}.stderr").write_text(result.stderr)
    results[name] = {"command": shlex.join(argv), "exit": result.returncode}
    assert result.returncode == expected_exit, (name, result.returncode, result.stderr)
    if expected_out is not None:
        assert result.stdout.split() == expected_out.split(), (name, result.stdout)
    if expected_error is not None:
        assert expected_error in result.stderr, (name, result.stderr)
    return result.stdout.strip()

try:
    results["host"] = platform.platform()
    results["wasmtime_version"] = run("wasmtime-version", ["wasmtime", "--version"])
    results["wasm_tools_version"] = run("wasm-tools-version", ["wasm-tools", "--version"])
    results["nix_store_tools"] = {
        tool: os.path.realpath(run(f"{tool}-path", ["which", tool]))
        for tool in ("wasmtime", "wasm-tools")
    }
    for arm in ("linear", "wasmgc"):
        raw = f"{arm}-unstripped.wasm"
        wasm = f"{arm}.wasm"
        run(f"{arm}-parse", ["wasm-tools", "parse", f"{arm}.wat", "-o", raw])
        run(f"{arm}-strip", ["wasm-tools", "strip", raw, "-o", wasm])
        validate = ["wasm-tools", "validate"]
        if arm == "linear":
            validate.append("--features=-gc")
        run(f"{arm}-validate", validate + [wasm])
        content = Path(wasm).read_bytes()
        results[f"{arm}_bytes"] = len(content)
        results[f"{arm}_sha256"] = hashlib.sha256(content).hexdigest()

    run("linear-positive", ["wasmtime", "run", "-W", "gc=n", "--invoke", "run",
                            "linear.wasm", "1"],
        expected_out="262176 1081344 16908288 2048 1280 1")
    run("wasmgc-positive", ["wasmtime", "run", "-W", "gc=y", "--invoke", "run",
                            "wasmgc.wasm"],
        expected_out="262176 1081344 16908288")
    run("linear-no-collection", ["wasmtime", "run", "-W", "gc=n", "--invoke",
                                 "run", "linear.wasm", "0"],
        expected_exit=134, expected_error="unreachable")
    run("wasmgc-disabled", ["wasmtime", "run", "-W", "gc=n", "--invoke", "run",
                            "wasmgc.wasm"],
        expected_exit=1, expected_error="GC proposal is disabled")
finally:
    print(json.dumps(results, indent=2))
