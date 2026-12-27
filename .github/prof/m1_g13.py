import bisect
import collections
import importlib.util
import json
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
corpus, binary, sbcl, output = map(Path, sys.argv[1:5])
name = sys.argv[5]
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)

summary = {"name": name}
for engine, runner in (("sbcl", sbcl), ("ncl", binary)):
    command = supervisor._command(
        engine=engine, runner=str(runner), mode="default",
        driver=root / f"conformance/cl-bench/{engine}-driver.lisp", cwd=corpus,
        selection=(name,), minimum_sample_seconds=0.000001,
    )
    started = time.monotonic()
    process = supervisor._run_child(command, corpus, timeout=300)
    elapsed = time.monotonic() - started
    (output / f"{engine}.stdout").write_text(process.stdout or "")
    (output / f"{engine}.stderr").write_text(process.stderr or "")
    report = supervisor._json_result(process.stdout or "")
    row = report.get("benchmarks", {}).get(name) if report else None
    if process.returncode != 0 or not row or not supervisor._valid_passed_row(row):
        raise RuntimeError(f"{name} {engine}: failed or timed out, exit={process.returncode}")
    summary[engine] = {"wall_seconds": elapsed, "samples": row["times"], "status": row["status"]}
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")

sbcl_full_pass = statistics.median(summary["sbcl"]["samples"]) * len(summary["sbcl"]["samples"])
limit = max(20.0, sbcl_full_pass * 50)
summary.update(sbcl_full_pass_seconds=sbcl_full_pass, limit_seconds=limit,
               difference_seconds=summary["ncl"]["wall_seconds"] - limit)
(output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")

core = (root / "conformance/cl-bench/driver-core.lisp").read_text()
substitutions = {
    "        (load-passing-benchmark-sources)": '        (progn (emit-stage-marker "g13-load" "-") (load-passing-benchmark-sources) (emit-stage-marker "g13-register" "-"))',
    "                      (when setup (funcall setup))": '                      (progn (emit-stage-marker "g13-setup" name) (when setup (funcall setup)) (emit-stage-marker "g13-gc" name))',
    "                      (benchmark-gc)": '                      (progn (benchmark-gc) (emit-stage-marker "g13-body" name))',
    "                            (funcall function)": '                            (progn (funcall function) (emit-stage-marker "g13-other" name))',
}
for old, new in substitutions.items():
    if core.count(old) != 1:
        raise ValueError(f"expected one instrumented form: {old}")
    core = core.replace(old, new)
(output / "driver-core.lisp").write_text(core)
(output / "ncl-driver.lisp").write_text((root / "conformance/cl-bench/ncl-driver.lisp").read_text())
command = supervisor._command(engine="ncl", runner=str(binary), mode="default",
                              driver=output / "ncl-driver.lisp", cwd=corpus,
                              selection=(name,), minimum_sample_seconds=0.000001)
perf_data = output / "perf.data"
argv = ["timeout", "-s", "KILL", "150", "perf", "record", "--clockid", "mono", "-e", "cpu-clock", "-F", "199", "-o", str(perf_data), "--", "timeout", "--foreground", "120", *command]
markers = [(time.monotonic(), "startup")]
with (output / "profile.stdout").open("w") as stdout, (output / "profile.stderr").open("w") as stderr:
    process = subprocess.Popen(argv, cwd=corpus, stdout=stdout, stderr=subprocess.PIPE, text=True)
    for line in process.stderr:
        stderr.write(line)
        if match := re.match(r"CL-BENCH-STAGE g13-(load|register|setup|gc|body|other) ", line):
            markers.append((time.monotonic(), match.group(1)))
    status = process.wait()
end = time.monotonic()
if status not in (0, 124):
    raise RuntimeError(f"{name}: profile exited {status}")
if not {"load", "setup", "gc", "body", "other"} <= {phase for _, phase in markers}:
    raise RuntimeError(f"{name}: missing phase markers")
times = collections.Counter()
for (start, phase), (finish, _) in zip(markers, markers[1:] + [(end, "end")]):
    times[phase] += finish - start
script = subprocess.run(["perf", "script", "-i", str(perf_data), "-F", "comm,time,ip,sym"], capture_output=True, text=True, check=True)
(output / "perf-script.txt").write_text(script.stdout)
(output / "perf-script.stderr").write_text(script.stderr)
samples = collections.defaultdict(collections.Counter)
timestamps = [stamp for stamp, _ in markers]
for line in script.stdout.splitlines():
    match = re.match(r"\s*ncl\s+(\d+\.\d+):\s+[0-9a-fA-F]+\s+(\S.*)", line)
    if match:
        index = bisect.bisect_right(timestamps, float(match.group(1))) - 1
        if index >= 0:
            samples[markers[index][1]][match.group(2)] += 1
if not samples["load"] or not samples["body"]:
    raise RuntimeError(f"{name}: missing load or body samples")
summary["profile"] = {"status": status, "completed_iterations": sum(phase == "other" for _, phase in markers),
                      "seconds": dict(times), "samples": {phase: {"total": sum(counts.values()), "top": counts.most_common(50)} for phase, counts in samples.items()}}
(output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2), flush=True)
