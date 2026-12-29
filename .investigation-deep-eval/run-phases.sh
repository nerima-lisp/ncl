#!/bin/sh
set -eu
for wrap in "(list 'progn x)" "(list '+ x 1)" "(list 'if x 1 2)"; do
  for body in '(eval x)' "(compile nil (list 'lambda () x))"; do
    python3 -u .investigation-deep-eval/phases.py target/llvm-cov-target/debug/ncl 500000 "$wrap" "$body"
  done
done
