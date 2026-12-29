import json
import re
import subprocess
import sys
from pathlib import Path

binary, corpus, output = map(Path, sys.argv[1:])
output.mkdir(parents=True, exist_ok=True)
rows = []
for size in (500_000, 1_000_000, 2_000_000):
    program = output / f"walk-scale-{size}.lisp"
    program.write_text(f'''(load "package.lisp")
(export (intern "*MISC-DIR*" "CL-BENCH") (find-package "CL-BENCH"))
(load "files/misc.lisp")
(defun measure-walk-scale ()
  (format *error-output* "WALK_SCALE_BEGIN~%")
  (finish-output *error-output*)
  (let* ((start (get-internal-real-time))
         (values (cl-bench.misc::make-big-list {size}))
         (elapsed (- (get-internal-real-time) start)))
    (format *error-output* "WALK_SCALE_END ~D ~D ~D~%" elapsed internal-time-units-per-second (length values))
    (finish-output *error-output*)))
(measure-walk-scale)
''')
    process = subprocess.run([str(binary), "--load", str(program)], cwd=corpus, capture_output=True, text=True, timeout=120, check=False)
    (output / f"walk-scale-{size}.stdout").write_text(process.stdout)
    (output / f"walk-scale-{size}.stderr").write_text(process.stderr)
    if process.returncode != 0:
        raise RuntimeError(f"size {size}: exit {process.returncode}")
    begin = process.stderr.index("WALK_SCALE_BEGIN\n") + len("WALK_SCALE_BEGIN\n")
    end = process.stderr.index("WALK_SCALE_END ", begin)
    timing = re.search(r"WALK_SCALE_END (\d+) (\d+) (\d+)", process.stderr[end:])
    if timing is None or int(timing.group(3)) != size:
        raise RuntimeError(f"size {size}: invalid result")
    collections = [int(value) for value in re.findall(r"^WALK_SCALE_GC_NS (\d+)$", process.stderr[begin:end], re.MULTILINE)]
    rows.append({"size": size, "elapsed_seconds": int(timing.group(1)) / int(timing.group(2)), "gc_count": len(collections), "gc_seconds": sum(collections) / 1_000_000_000, "gc_nanoseconds": collections})
    (output / "walk-scale.json").write_text(json.dumps(rows, indent=2) + "\n")
