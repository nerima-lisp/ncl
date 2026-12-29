import importlib.util
import json
import os
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
corpus, sbcl_report, output = map(Path, sys.argv[1:4])
binaries = [Path(arg) for arg in sys.argv[4:]]
names = ("STAK", "MRG32K3A", "WALK-LIST/SEQ", "STRING-CONCAT")
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
medians = supervisor._load_sbcl_medians(sbcl_report)
core = (root / "conformance/cl-bench/driver-core.lisp").read_text()
replacements = {
    "                      (when setup (funcall setup))": '                      (progn (emit-stage-marker "speed-setup" name) (when setup (funcall setup)) (emit-stage-marker "speed-gc" name))',
    "                      (benchmark-gc)": '                      (progn (benchmark-gc) (emit-stage-marker "speed-body" name))',
    "                            (funcall function)": '                            (progn (funcall function) (emit-stage-marker "speed-other" name))',
}
for old, new in replacements.items():
    if core.count(old) != 1:
        raise ValueError(f"expected exactly one marker location: {old}")
    core = core.replace(old, new)
output.mkdir(parents=True, exist_ok=True)
(output / "driver-core.lisp").write_text(core)
(output / "ncl-driver.lisp").write_text((root / "conformance/cl-bench/ncl-driver.lisp").read_text())
summary = []
for version, binary in zip(("old", "middle", "baseline", "candidate"), binaries, strict=True):
    for name in names:
        limit = supervisor._benchmark_timeout(20.0, medians[name.casefold()])
        command = supervisor._command(engine="ncl", runner=str(binary), mode="default", driver=output / "ncl-driver.lisp", cwd=corpus, selection=(name,), minimum_sample_seconds=0.000001)
        stem = f"{version}-{name.replace('/', '-')}"
        markers = []
        start = time.monotonic()
        with (output / f"{stem}.stdout").open("w") as stdout, (output / f"{stem}.stderr").open("w") as stderr:
            process = subprocess.Popen(command, cwd=corpus, stdout=stdout, stderr=subprocess.PIPE, text=True, start_new_session=True)
            def read_markers():
                for line in process.stderr:
                    stderr.write(line)
                    if line.startswith("CL-BENCH-STAGE speed-"):
                        markers.append((time.monotonic(), line.split()[1][6:]))
            reader = threading.Thread(target=read_markers)
            reader.start()
            try:
                process.wait(timeout=max(0.0, limit - (time.monotonic() - start)))
                timed_out = False
            except subprocess.TimeoutExpired:
                timed_out = True
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                process.wait()
            reader.join()
        end = time.monotonic()
        phases = {}
        for (begin, phase), (finish, _) in zip(markers, markers[1:] + [(end, "end")]):
            phases[phase] = phases.get(phase, 0.0) + finish - begin
        report = supervisor._json_result((output / f"{stem}.stdout").read_text())
        row = report.get("benchmarks", {}).get(name) if report else None
        status = "timeout" if timed_out else ("passed" if process.returncode == 0 and row and supervisor._valid_passed_row(row) else "failed")
        summary.append({"version": version, "binary": str(binary), "name": name, "status": status, "exit_code": process.returncode, "wall_seconds": end - start, "limit_seconds": limit, "phase_seconds": phases, "body_calls": sum(phase == "other" for _, phase in markers)})
        (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
