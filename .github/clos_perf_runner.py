#!/usr/bin/env python3
import os
import sys


runner = os.environ["CLOS_PERF_NCL"]
arguments = [runner, *sys.argv[1:]]
if "*cl-bench-preflight-file* nil" in sys.argv[-1]:
    arguments = ["perf", "record", "-F", "99", "-g", "--clockid", "mono", "-o", os.environ["CLOS_PERF_DATA"], "--", *arguments]
os.execvp(arguments[0], arguments)
