#!/usr/bin/env python3
import ast
import json
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
names = ["generic_dispatch", "initialization_dispatch", "cache_lookup", "cache_hit", "cache_miss", "cache_needs_classes", "uncached_selection", "uncached_initialization", "builtin_symbol", "runtime_function", "package_intern", "class_designator", "make_instance_body", "runtime_class", "heap_allocation_attempts", "heap_allocation_bytes", "gc", "reconciled_objects", "reconciled_bytes"]
result = {}
for version in ("baseline", "candidate"):
    measurements = {}
    for runs in (1, 2):
        log = (root / f"counter-{version}-{runs}.txt").read_text()
        matches = re.findall(r"GF_DIAG (\[[^\n]+\])", log)
        if len(matches) != 1:
            raise ValueError(f"{version} runs={runs}: expected one counter record, got {len(matches)}")
        values = ast.literal_eval(matches[0])
        if len(values) != len(names) or not all(isinstance(value, int) and value >= 0 for value in values):
            raise ValueError(f"{version} runs={runs}: malformed counters")
        measurements[runs] = values
    result[version] = {name: measurements[2][i] - measurements[1][i] for i, name in enumerate(names)}
    result[version]["raw_runs_1"] = measurements[1]
    result[version]["raw_runs_2"] = measurements[2]
(root / "counters-summary.json").write_text(json.dumps(result, indent=2) + "\n")
print(json.dumps(result, indent=2))
