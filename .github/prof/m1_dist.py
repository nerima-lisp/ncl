import importlib.util
import json
import re
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
corpus, binary, output = map(Path, sys.argv[1:])
rows = json.loads((output / "ncl.json").read_text())["benchmarks"]
expected = set(supervisor._comparison_benchmarks())
if set(rows) != expected or len(rows) != 65:
    raise ValueError("benchmark inventory differs from the expected 65 names")
if any(row.get("status") not in {"passed", "failed", "timeout", "disabled"} for row in rows.values()):
    raise ValueError("invalid benchmark status")

failures = []
for index, (name, row) in enumerate(rows.items()):
    needed = {"CLOS/method+after", "WALK-LIST/SEQ", "fill-strings/adjustable"}
    if name == "WALK-LIST/MESS" or (row["status"] == "passed" and name not in needed):
        continue
    prefix = output / f"profile-{index:02d}"
    command = supervisor._command(
        engine="ncl", runner=str(binary), mode="default",
        driver=root / "conformance/cl-bench/ncl-driver.lisp", cwd=corpus,
        selection=(name,), minimum_sample_seconds=0.000001,
    )
    with prefix.with_suffix(".log").open("w") as log:
        log.write(f"benchmark: {name}\n")
        log.flush()
        result = subprocess.run(
            ["timeout", "-s", "KILL", "75", "perf", "record", "-e", "cpu-clock", "-F", "199", "-g", "-o", str(prefix) + ".data", "--", "timeout", "--foreground", "-s", "KILL", "45", *command],
            cwd=corpus, stdout=log, stderr=log, check=False,
        )
        log.write(f"record exit: {result.returncode}\n")
    with prefix.with_suffix(".txt").open("w") as report:
        report.write(f"benchmark: {name}\n")
        report.flush()
        result = subprocess.run(
            ["perf", "report", "-i", str(prefix) + ".data", "--stdio", "--no-children", "-g", "none", "--percent-limit", "0.7"],
            stdout=report, stderr=report, check=False,
        )
        report.write(f"report exit: {result.returncode}\n")
    contents = prefix.with_suffix(".txt").read_text()
    if result.returncode or not re.search(r"^# Samples: [1-9]", contents, re.MULTILINE) or "failed to process sample" in contents:
        failures.append(name)
if failures:
    raise RuntimeError(f"perf report failed for: {', '.join(failures)}")
