#!/usr/bin/env bash
# usage: gdb.sh <ncl> <ansi root>; backtraces for the reduced form, SYMBOL-VALUE and BOUNDP.1
H=$(cd "$(dirname "$0")" && pwd)
bt(){ timeout 300 gdb -q -batch -ex 'set pagination off' -ex 'handle SIGSEGV stop nopass' -ex run -ex 'info registers' -ex 'x/8i $pc-20' -ex 'x/4i $pc' -ex 'bt 40' --args "$@" 2>&1 | grep -v '^\[' | tail -n 90; }
for f in b2 e1; do echo "=== $f"; bt "$1" --load "$H/q/$f.lsp"; done
cat > /tmp/boundp.lsp <<'L'
(declaim (optimize (safety 3)))
(load "gclload1.lsp")
(load "symbols/load.lsp")
(in-package :cl-test)
(regression-test:do-test 'cl-test::boundp.1)
L
echo "=== BOUNDP.1"; cd "$2" && bt "$1" --load /tmp/boundp.lsp
