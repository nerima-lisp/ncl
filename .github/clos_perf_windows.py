import json
from pathlib import Path
import sys


prefix = Path(sys.argv[1])
events = [json.loads(line) for line in prefix.with_suffix(".stages.jsonl").read_text().splitlines()]
execute = next(event for event in events if event.get("marker", "").startswith("CL-BENCH-STAGE execute "))
events = [event for event in events if event["pid"] == execute["pid"]]
started = next(event["monotonic"] for event in events if event["event"] == "start")
finish = next(event["elapsed"] for event in events if event.get("marker", "").startswith("CL-BENCH-STAGE finish "))
report = json.loads(prefix.with_suffix(".json").read_text())
benchmark = next(iter(report["benchmarks"].values()))
if benchmark["status"] != "passed" or len(benchmark["times"]) != 1:
    raise ValueError("benchmark did not produce one passing sample")
body_start = finish - benchmark["times"][0]
if not execute["elapsed"] <= body_start <= finish:
    raise ValueError("estimated sample interval is outside execute")
print(f"{started + execute['elapsed']:.9f} {started + body_start:.9f} {started + finish:.9f}")
