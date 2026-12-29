#!/usr/bin/env bash
set -euo pipefail
if [[ "$*" == *'cl-bench-driver-mode* :run'* ]]; then
  exec perf record -F 499 --call-graph dwarf -o "$EQL_OUTPUT" -- "$EQL_NCL" "$@"
fi
exec "$EQL_NCL" "$@"
