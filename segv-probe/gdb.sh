#!/usr/bin/env bash
# usage: gdb.sh <ncl> <ansi root>; backtraces for the reduced form, SYMBOL-VALUE and BOUNDP.1
H=$(cd "$(dirname "$0")" && pwd)
bt(){ timeout 300 gdb -q -batch -ex 'set pagination off' -ex 'handle SIGSEGV stop nopass' -ex run -ex 'info registers' -ex 'x/8i $pc-20' -ex 'x/4i $pc' -ex 'bt 40' --args "$@" 2>&1 | grep -v '^\[' | tail -n 90; }
for f in b9 n1 o4 w1; do echo "=== $f"; bt "$1" --load "$H/q/$f.lsp"; done
