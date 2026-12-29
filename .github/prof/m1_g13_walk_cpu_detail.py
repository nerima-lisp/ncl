import json
import subprocess
import sys
import time
from pathlib import Path

binary, corpus, output = map(Path, sys.argv[1:])
program = output / "walk-cpu-detail.lisp"
program.write_text('''(load "package.lisp")
(export (intern "*MISC-DIR*" "CL-BENCH") (find-package "CL-BENCH"))
(load "files/misc.lisp")
(defun profile-walk-detail ()
  (dotimes (iteration 5)
    (format *error-output* "WALK_DETAIL_BEGIN ~D~%" iteration)
    (finish-output *error-output*)
    (let ((value (cl-bench.misc::make-big-list 2000000)))
      (format *error-output* "WALK_DETAIL_END ~D ~D~%" iteration (length value))
      (finish-output *error-output*))))
(profile-walk-detail)
''')
command = ["perf", "record", "-g", "--call-graph", "fp", "-F", "199", "-e", "cpu-clock", "-o", str(output / "perf.data"), "--", str(binary), "--load", str(program)]
events = []
with (output / "stdout.txt").open("w") as stdout, (output / "stderr.txt").open("w") as stderr:
    process = subprocess.Popen(command, cwd=corpus, stdout=stdout, stderr=subprocess.PIPE, text=True)
    for line in process.stderr:
        now = time.monotonic()
        stderr.write(line)
        if line.startswith("WALK_DETAIL_"):
            events.append([now, line.strip()])
    status = process.wait(timeout=240)
if status != 0 or len(events) != 10:
    raise RuntimeError(f"profiler exit {status}, marker count {len(events)}")
for i in range(5):
    if events[2 * i][1] != f"WALK_DETAIL_BEGIN {i}" or events[2 * i + 1][1] != f"WALK_DETAIL_END {i} 2000000":
        raise RuntimeError(f"invalid iteration {i}")
(output / "events.json").write_text(json.dumps(events, indent=2) + "\n")
