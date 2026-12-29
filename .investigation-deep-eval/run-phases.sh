#!/bin/sh
set -eu
for depth in 125000 200000 250000 500000; do
  for wrap in "(list 'progn x)" "(list '+ x 1)" "(list 'if x 1 2)"; do
    for body in '(eval x)' "(compile nil (list 'lambda () x))"; do
      python3 -u .investigation-deep-eval/phases.py target/llvm-cov-target/debug/ncl "$depth" "$wrap" "$body"
    done
  done
done
