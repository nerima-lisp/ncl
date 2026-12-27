import importlib.util
import json
import statistics
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
corpus, baseline, candidate, sbcl, output = map(Path, sys.argv[1:])
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
results = []
for index, (name, engine, runner) in enumerate((
    ("sbcl", "sbcl", sbcl),
    ("base", "ncl", baseline),
    ("candidate", "ncl", candidate),
    ("candidate", "ncl", candidate),
    ("base", "ncl", baseline),
)):
    command = supervisor._command(
        engine=engine, runner=str(runner), mode="default",
        driver=root / f"conformance/cl-bench/{engine}-driver.lisp", cwd=corpus,
        selection=("STAK",), minimum_sample_seconds=0.000001,
    )
    start = time.monotonic()
    process = supervisor._run_child(command, corpus, timeout=300)
    seconds = time.monotonic() - start
    (output / f"{index}-{name}.stdout").write_text(process.stdout or "")
    (output / f"{index}-{name}.stderr").write_text(process.stderr or "")
    report = supervisor._json_result(process.stdout or "")
    row = report.get("benchmarks", {}).get("STAK") if report else None
    passed = process.returncode == 0 and row is not None and supervisor._valid_passed_row(row)
    result = {"name": name, "exit": process.returncode, "wall_seconds": seconds,
              "status": "passed" if passed else "timeout" if process.returncode is None else "failed"}
    if passed and name == "sbcl":
        result["full_pass_seconds"] = statistics.median(row["times"]) * len(row["times"])
        result["limit_seconds"] = max(20.0, result["full_pass_seconds"] * 50)
    results.append(result)
    (output / "summary.json").write_text(json.dumps(results, indent=2) + "\n")
    if not passed:
        raise RuntimeError(f"{name} did not complete: {result['status']}")
print(json.dumps(results, indent=2), flush=True)
