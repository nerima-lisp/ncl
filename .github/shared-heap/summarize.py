import json
from pathlib import Path
import statistics
import sys

root = Path(sys.argv[1])
summary = {}
for benchmark in ("MRG32K3A", "EQL-SPECIALIZED-FIB"):
    summary[benchmark] = {}
    for version in ("baseline", "candidate"):
        rows = [
            json.loads((root / f"{version}-{round_number}.json").read_text())["benchmarks"][benchmark]
            for round_number in range(1, 6)
        ]
        durations = [row["wall_time_seconds"] for row in rows]
        summary[benchmark][version] = {
            "runs": [{"status": row["status"], "wall_time_seconds": row["wall_time_seconds"]} for row in rows],
            "median_wall_seconds": statistics.median(durations) if all(row["status"] == "passed" for row in rows) else None,
        }
        isolated = [
            json.loads((root / f"{version}-{round_number}-{benchmark}.json").read_text())["benchmarks"][benchmark]
            for round_number in range(1, 6)
        ]
        summary[benchmark][version]["isolated_runs"] = [
            {"status": row["status"], "wall_time_seconds": row["wall_time_seconds"]} for row in isolated
        ]
        summary[benchmark][version]["isolated_median_wall_seconds"] = (
            statistics.median(row["wall_time_seconds"] for row in isolated)
            if all(row["status"] == "passed" for row in isolated)
            else None
        )
print(json.dumps(summary, indent=2))
