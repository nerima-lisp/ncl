#!/usr/bin/env bash
set -euo pipefail
if [[ "$*" == *'cl-bench-driver-mode* :run'* ]]; then
  exec "$DIAG_NCL" "$@" 2> "$DIAG_OUTPUT"
fi
exec "$DIAG_NCL" "$@"
