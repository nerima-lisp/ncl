#!/usr/bin/env bash
set -euo pipefail
if [[ "$*" == *'cl-bench-driver-mode* :run'* ]]; then
  exec perf record -F 499 --call-graph dwarf -o "$STAK_PERF" -- "$STAK_NCL" "$@"
fi
exec "$STAK_NCL" "$@"
