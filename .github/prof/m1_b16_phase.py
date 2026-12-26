import bisect
import collections
import importlib.util
import json
import re
import subprocess
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
corpus, binary, output = map(Path, sys.argv[1:])
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)

core = (root / "conformance/cl-bench/driver-core.lisp").read_text()
substitutions = {
    "        (load-passing-benchmark-sources)": '        (progn (emit-stage-marker "b16-load" "-") (load-passing-benchmark-sources) (emit-stage-marker "b16-register" "-"))',
    "                      (when setup (funcall setup))": '                      (progn (emit-stage-marker "b16-setup" name) (when setup (funcall setup)) (emit-stage-marker "b16-gc" name))',
    "                      (benchmark-gc)": '                      (progn (benchmark-gc) (emit-stage-marker "b16-body" name))',
    "                            (funcall function)": '                            (progn (funcall function) (emit-stage-marker "b16-other" name))',
}
for old, new in substitutions.items():
    if core.count(old) != 1:
        raise ValueError(f"expected one instrumented form: {old}")
    core = core.replace(old, new)
(output / "driver-core.lisp").write_text(core)
(output / "ncl-driver.lisp").write_text((root / "conformance/cl-bench/ncl-driver.lisp").read_text())

for name in ("DDERIV", "BOEHM-GC", "SUM-PERMUTATIONS"):
    target = output / name
    target.mkdir()
    command = supervisor._command(
        engine="ncl", runner=str(binary), mode="default", driver=output / "ncl-driver.lisp",
        cwd=corpus, selection=(name,), minimum_sample_seconds=0.000001,
    )
    perf_data = target / "perf.data"
    argv = ["timeout", "-s", "KILL", "150", "perf", "record", "--clockid", "mono", "-e", "cpu-clock", "-F", "199", "-o", str(perf_data), "--", "timeout", "--foreground", "-s", "KILL", "120", *command]
    markers = [(time.monotonic(), "startup")]
    with (target / "process.stdout").open("w") as stdout, (target / "process.stderr").open("w") as stderr:
        process = subprocess.Popen(argv, cwd=corpus, stdout=stdout, stderr=subprocess.PIPE, text=True)
        for line in process.stderr:
            stderr.write(line)
            if match := re.match(r"CL-BENCH-STAGE b16-(load|register|setup|gc|body|other) ", line):
                markers.append((time.monotonic(), match.group(1)))
        status = process.wait()
    end = time.monotonic()
    if status not in (0, 124):
        raise RuntimeError(f"{name}: profile process exited {status}")
    if not {"load", "setup", "gc", "body", "other"} <= {phase for _, phase in markers}:
        raise RuntimeError(f"{name}: missing phase markers")
    times = collections.Counter()
    for (start, phase), (finish, _) in zip(markers, markers[1:] + [(end, "end")]):
        times[phase] += finish - start
    samples = collections.defaultdict(collections.Counter)
    script = subprocess.run(["perf", "script", "-i", str(perf_data), "-F", "comm,time,ip,sym"], capture_output=True, text=True, check=True)
    (target / "perf-script.txt").write_text(script.stdout)
    (target / "perf-script.stderr").write_text(script.stderr)
    timestamps = [stamp for stamp, _ in markers]
    for line in script.stdout.splitlines():
        match = re.match(r"\s*ncl\s+(\d+\.\d+):\s+[0-9a-fA-F]+\s+(\S.*)", line)
        if not match:
            continue
        index = bisect.bisect_right(timestamps, float(match.group(1))) - 1
        if index >= 0:
            samples[markers[index][1]][match.group(2)] += 1
    if any(not samples[phase] for phase in ("load", "setup", "gc", "body")):
        raise RuntimeError(f"{name}: missing samples in a measured phase")
    summary = {"status": status, "completed_iterations": sum(phase == "other" for _, phase in markers), "seconds": dict(times), "samples": {phase: {"total": sum(counts.values()), "top": counts.most_common(50)} for phase, counts in samples.items()}, "markers": markers}
    (target / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(name, json.dumps({key: value for key, value in summary.items() if key != "markers"}, indent=2), flush=True)
