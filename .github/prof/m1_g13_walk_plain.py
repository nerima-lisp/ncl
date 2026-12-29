import importlib.util
import json
import statistics
import subprocess
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
engine, runner, corpus, output = sys.argv[1:]
corpus, output = Path(corpus), Path(output)
output.mkdir(parents=True, exist_ok=True)
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
driver = root / f"conformance/cl-bench/{engine}-driver.lisp"
command = supervisor._command(engine=engine, runner=runner, mode="default", driver=driver, cwd=corpus, selection=("WALK-LIST/SEQ",), minimum_sample_seconds=0.000001)
start = time.monotonic()
with (output / f"{engine}.stdout").open("w") as stdout, (output / f"{engine}.stderr").open("w") as stderr:
    result = subprocess.run(command, cwd=corpus, stdout=stdout, stderr=stderr, check=False)
wall = time.monotonic() - start
report = supervisor._json_result((output / f"{engine}.stdout").read_text())
row = (report or {}).get("benchmarks", {}).get("WALK-LIST/SEQ")
if result.returncode != 0 or not row or row.get("status") != "passed":
    raise RuntimeError(f"{engine}: exit={result.returncode}, row={row}")
metadata = row.get("sample_metadata", [])
if len(row.get("times", [])) != 100 or len(metadata) != 100:
    raise RuntimeError(f"{engine}: expected 100 complete samples with metadata")
repetitions = [sample["repetitions"] for sample in metadata]
summary = {"engine": engine, "status": row["status"], "wall_seconds": wall, "sample_count": len(metadata), "body_recorded_seconds": sum(sample["duration_seconds"] for sample in metadata), "body_recorded_repetitions": sum(repetitions), "repetitions_min": min(repetitions), "repetitions_median": statistics.median(repetitions), "repetitions_max": max(repetitions), "full_pass_median_seconds": statistics.median(row["times"]) * len(row["times"]), "sample_metadata": metadata}
(output / f"{engine}.json").write_text(json.dumps(summary, indent=2) + "\n")
