#!/usr/bin/env bash
set -euo pipefail
if [[ "$*" == *'cl-bench-driver-mode* :run'* ]]; then
  if [[ "$GF_MODE" == perf ]]; then
    exec perf record -F 499 --call-graph dwarf -o "$GF_OUTPUT" -- "$GF_NCL" "$@"
  fi
  if [[ "$GF_MODE" == counters ]]; then
    exec "$GF_NCL" "$@" 2> "$GF_OUTPUT"
  fi
fi
exec "$GF_NCL" "$@"
