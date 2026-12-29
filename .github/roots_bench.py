import json
import os
from pathlib import Path
import statistics
import subprocess
import sys


root = Path.cwd()
corpus = Path(sys.argv[1])
output = Path(sys.argv[2])
output.mkdir(parents=True, exist_ok=True)
variants = {"baseline": root / "baseline/target/release/ncl", "candidate": root / "target/release/ncl"}
names = ("CLOS/methodcalls", "CLOS/instantiate")
measurements = {name: {variant: [] for variant in variants} for name in names}
for round_number in range(1, 6):
    order = ("baseline", "candidate") if round_number % 2 else ("candidate", "baseline")
    for name in names:
        for variant in order:
            label = f"{round_number}-{variant}-{name.split('/')[-1]}"
            trace = output / f"{label}.stages.jsonl"
            environment = os.environ.copy()
            environment.pop("NCL_CL_BENCH_SBCL_RESULTS", None)
            environment.pop("NCL_CL_BENCH_CHECKPOINT", None)
            environment["CLOS_STAGE_TRACE"] = str(trace)
            command = [
                sys.executable, str(root / ".github/roots_stage_trace.py"),
                str(root / "conformance/cl-bench/driver_supervisor.py"),
                "--engine", "ncl", "--runner", str(variants[variant]),
                "--mode", "default", "--driver", str(root / "conformance/cl-bench/ncl-driver.lisp"),
                "--cwd", str(corpus), "--runs", "1", "--minimum-sample-seconds", "0.000001",
                "--child-timeout-seconds", "900", name,
            ]
            result = subprocess.run(command, env=environment, capture_output=True, text=True, check=False)
            (output / f"{label}.json").write_text(result.stdout)
            (output / f"{label}.stderr").write_text(result.stderr)
            if result.returncode:
                raise RuntimeError(f"{label}: supervisor exit {result.returncode}")
            report = json.loads(result.stdout)["benchmarks"][name]
            if report["status"] != "passed" or len(report["times"]) != 1:
                raise ValueError(f"{label}: benchmark did not complete")
            events = [json.loads(line) for line in trace.read_text().splitlines()]
            execute = next(event for event in events if event.get("marker") == f"CL-BENCH-STAGE execute {name}")
            finish = next(event for event in events if event["pid"] == execute["pid"] and event.get("marker") == f"CL-BENCH-STAGE finish {name}")
            preparation = finish["elapsed"] - execute["elapsed"] - report["times"][0]
            if preparation < 0:
                raise ValueError(f"{label}: negative estimated preparation")
            measurements[name][variant].append(preparation)
            print(f"{label}: prep={preparation:.6f}s body={report['times'][0]:.6f}s wall={report['wall_time_seconds']:.6f}s", flush=True)
            (output / "measurements.json").write_text(json.dumps(measurements, indent=2) + "\n")
for name, groups in measurements.items():
    for variant, values in groups.items():
        print(f"{name} {variant}: median={statistics.median(values):.6f}s values={values}", flush=True)
