import importlib.util
import json
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
corpus, normal, symbols, output = map(Path, sys.argv[1:5])
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
results = []
for name in ("DIV2-TEST-1", "STAK"):
    for kind, binary in (("normal", normal), ("symbols", symbols)):
        command = supervisor._command(
            engine="ncl", runner=str(binary), mode="default",
            driver=root / "conformance/cl-bench/ncl-driver.lisp", cwd=corpus,
            selection=(name,), minimum_sample_seconds=0.000001,
        )
        started = time.monotonic()
        process = supervisor._run_child(command, corpus, timeout=300)
        elapsed = time.monotonic() - started
        (output / f"{name}-{kind}.stdout").write_text(process.stdout or "")
        (output / f"{name}-{kind}.stderr").write_text(process.stderr or "")
        report = supervisor._json_result(process.stdout or "")
        row = report.get("benchmarks", {}).get(name) if report else None
        results.append({"name": name, "kind": kind, "wall_seconds": elapsed,
                        "exit": process.returncode, "row": row})
        (output / "standalone.json").write_text(json.dumps(results, indent=2) + "\n")
        if process.returncode != 0 or not row or not supervisor._valid_passed_row(row):
            raise RuntimeError(f"{name} {kind} failed or timed out")
