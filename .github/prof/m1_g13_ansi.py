import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import ansi_test_inclusion as inclusion

timing_path = Path(sys.argv[1])
sys.argv = [sys.argv[0], *sys.argv[2:]]
if sys.argv[1] == "baseline":
    inclusion._in_shard = lambda name, _index, _count: name == "FIND-ALL-SYMBOLS.1"
run_process = inclusion._run_process


def timed_process(*args, **kwargs):
    start = time.monotonic()
    try:
        return run_process(*args, **kwargs)
    finally:
        timing_path.write_text(json.dumps({"process_and_setup_seconds": time.monotonic() - start}) + "\n")


inclusion._run_process = timed_process
raise SystemExit(inclusion.main())
