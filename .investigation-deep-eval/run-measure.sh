#!/bin/sh
set -eu
python3 -u .investigation-deep-eval/measure.py 500000 target/debug/ncl target/llvm-cov-target/debug/ncl > .investigation-deep-eval/results-500000.jsonl
python3 -u .investigation-deep-eval/measure.py 125000 target/debug/ncl target/llvm-cov-target/debug/ncl > .investigation-deep-eval/results-125000.jsonl
python3 -u .investigation-deep-eval/measure.py 250000 target/debug/ncl target/llvm-cov-target/debug/ncl > .investigation-deep-eval/results-250000.jsonl
