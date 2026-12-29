import importlib.util
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[2]
corpus, runner, sbcl_report, output = map(Path, sys.argv[1:])
spec = importlib.util.spec_from_file_location("supervisor", root / "conformance/cl-bench/driver_supervisor.py")
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
medians = supervisor._load_sbcl_medians(sbcl_report)
limit = supervisor._benchmark_timeout(20.0, medians["walk-list/seq"])
command = supervisor._command(
    engine="ncl", runner=str(runner), mode="default",
    driver=root / "conformance/cl-bench/ncl-driver.lisp", cwd=corpus,
    selection=("WALK-LIST/SEQ",), minimum_sample_seconds=0.000001,
)
(output / "walk-limit.txt").write_text(f"{limit}\n")
with (output / "walk.stdout").open("w") as stdout, (output / "walk.stderr").open("w") as stderr:
    result = subprocess.run(
        ["timeout", "--signal=INT", "--kill-after=10s", str(limit),
         "perf", "record", "-F", "99", "-e", "cpu-clock", "-o", str(output / "walk.data"), "--", *command],
        cwd=corpus, stdout=stdout, stderr=stderr, check=False,
    )
(output / "walk-exit.txt").write_text(f"{result.returncode}\n")
if result.returncode not in (0, 124):
    raise SystemExit(f"WALK-LIST/SEQ profiler exited {result.returncode}")
