import importlib.util
import json
import os
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path

root = Path(__file__).resolve().parents[2]
engine, runner, corpus, output, variant = sys.argv[1:]
corpus, output = Path(corpus), Path(output)
output.mkdir(parents=True, exist_ok=True)
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
driver = root / f"conformance/cl-bench/{engine}-driver.lisp"
command = supervisor._command(engine=engine, runner=runner, mode="default", driver=driver, cwd=corpus, selection=("WALK-LIST/SEQ",), minimum_sample_seconds=0.000001)
form_index = command.index("--eval") + 1
form = command[form_index]
target = "(load " + supervisor._lisp_string(str(driver)) + ")"
if form.count(target) != 1:
    raise RuntimeError("driver load is not unique")
instrument = r'''
(defvar common-lisp-user::*walk-setup-count* 0)
(defvar common-lisp-user::*walk-setup-ticks* 0)
(defvar common-lisp-user::*walk-body-count* 0)
(defvar common-lisp-user::*walk-body-ticks* 0)
(defvar common-lisp-user::*walk-installed* nil)
(shadow "LOAD" (find-package "CL-BENCH"))
(setf (symbol-function (find-symbol "LOAD" (find-package "CL-BENCH")))
      (lambda (path &rest arguments)
        (prog1 (apply #'cl:load path arguments)
          (when (and (not common-lisp-user::*walk-installed*)
                     (string-equal (or (ignore-errors (pathname-name path)) "") "misc"))
            (let* ((package (find-package "CL-BENCH.MISC"))
                   (setup-name (find-symbol "SETUP-WALK-LIST/SEQ" package))
                   (body-name (find-symbol "WALK-LIST/SEQ" package))
                   (setup (symbol-function setup-name))
                   (body (symbol-function body-name)))
              (setf common-lisp-user::*walk-installed* t)
              (setf (symbol-function setup-name)
                    (lambda ()
                      (incf common-lisp-user::*walk-setup-count*)
                      (let ((start (get-internal-real-time)))
                        (prog1 (funcall setup)
                          (incf common-lisp-user::*walk-setup-ticks* (- (get-internal-real-time) start))))))
              (setf (symbol-function body-name)
                    (lambda ()
                      (incf common-lisp-user::*walk-body-count*)
                      (let ((start (get-internal-real-time)))
                        (prog1 (funcall body)
                          (incf common-lisp-user::*walk-body-ticks* (- (get-internal-real-time) start)))))))))))
'''
sbcl_gc = r'''
(format *error-output* "WALK_SBCL_GC ~D ~D~%" sb-ext:*gc-real-time* internal-time-units-per-second)
(finish-output *error-output*)
(push (lambda () (format *error-output* "WALK_SBCL_GC ~D ~D~%" sb-ext:*gc-real-time* internal-time-units-per-second) (finish-output *error-output*)) sb-ext:*after-gc-hooks*)
''' if engine == "sbcl" else ""
finish = r'''
(format *error-output* "WALK_PHASES ~D ~D ~D ~D ~D~%"
 common-lisp-user::*walk-setup-count* common-lisp-user::*walk-setup-ticks*
 common-lisp-user::*walk-body-count* common-lisp-user::*walk-body-ticks* internal-time-units-per-second)
(finish-output *error-output*)
'''
sbcl_final = r'''(format *error-output* "WALK_SBCL_GC_FINAL ~D ~D~%" sb-ext:*gc-real-time* internal-time-units-per-second) (finish-output *error-output*)''' if engine == "sbcl" else ""
command[form_index] = form.replace(target, "(progn " + instrument + sbcl_gc + target + finish + sbcl_final + ")")
environment = os.environ.copy()
if variant == "gc64":
    environment["NCL_WALK_DIAG_GC_64M"] = "1"
else:
    environment.pop("NCL_WALK_DIAG_GC_64M", None)
events = []
start = time.monotonic()
with (output / f"{variant}.stdout").open("w") as stdout, (output / f"{variant}.stderr").open("w") as stderr:
    process = subprocess.Popen(command, cwd=corpus, stdout=stdout, stderr=subprocess.PIPE, text=True, env=environment, start_new_session=True)
    for line in process.stderr:
        timestamp = time.monotonic()
        stderr.write(line)
        if line.startswith(("CL-BENCH-STAGE ", "WALK_DIAG_GC_NS ", "WALK_SBCL_GC ", "WALK_SBCL_GC_FINAL ", "WALK_PHASES ")):
            events.append((timestamp, line.strip()))
    status = process.wait()
end = time.monotonic()
report = supervisor._json_result((output / f"{variant}.stdout").read_text())
row = (report or {}).get("benchmarks", {}).get("WALK-LIST/SEQ")
if status != 0 or not row or row.get("status") != "passed":
    raise RuntimeError(f"{variant}: status={status}, row={row}")
if len(row.get("times", [])) != 100:
    raise RuntimeError(f"{variant}: expected 100 samples")
phases = [re.fullmatch(r"WALK_PHASES (\d+) (\d+) (\d+) (\d+) (\d+)", line) for _, line in events if line.startswith("WALK_PHASES ")]
if len(phases) != 1 or phases[0] is None:
    raise RuntimeError(f"{variant}: no phase counters")
setup_count, setup_ticks, body_count, body_ticks, units = map(int, phases[0].groups())
if setup_count == 0 or body_count == 0 or units == 0:
    raise RuntimeError(f"{variant}: benchmark wrappers did not run")
execute = [timestamp for timestamp, line in events if line == "CL-BENCH-STAGE execute WALK-LIST/SEQ"]
finish_times = [timestamp for timestamp, line in events if line == "CL-BENCH-STAGE finish WALK-LIST/SEQ"]
if len(execute) != 1 or len(finish_times) != 1:
    raise RuntimeError(f"{variant}: benchmark stage markers missing")
inside = [(t, line) for t, line in events if execute[0] <= t <= finish_times[0]]
if engine == "ncl":
    gc_values = [int(line.rsplit(" ", 1)[1]) for _, line in inside if line.startswith("WALK_DIAG_GC_NS ")]
    gc_seconds = sum(gc_values) / 1_000_000_000
    gc_count = len(gc_values)
else:
    counters = [(t, *map(int, line.split()[1:])) for t, line in events if line.startswith(("WALK_SBCL_GC ", "WALK_SBCL_GC_FINAL "))]
    before = [item for item in counters if item[0] < execute[0]]
    after = [item for item in counters if item[0] >= finish_times[0]]
    if not before or not after or before[-1][2] != after[0][2]:
        raise RuntimeError("SBCL GC counters missing or inconsistent")
    gc_seconds = (after[0][1] - before[-1][1]) / before[-1][2]
    gc_count = sum(line.startswith("WALK_SBCL_GC ") for _, line in inside)
samples = row.get("sample_metadata", [])
summary = {"engine": engine, "variant": variant, "wall_seconds": end - start, "execute_seconds": finish_times[0] - execute[0], "setup_count": setup_count, "setup_seconds": setup_ticks / units, "body_count": body_count, "body_seconds": body_ticks / units, "gc_count": gc_count, "gc_seconds": gc_seconds, "sample_count": len(row.get("times", [])), "sample_metadata": samples, "sbcl_full_pass_median_seconds": statistics.median(row["times"]) * len(row["times"]), "status": row["status"]}
(output / f"{variant}.json").write_text(json.dumps(summary, indent=2) + "\n")
