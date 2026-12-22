#!/usr/bin/env bash
# usage: probe.sh <ncl>; one line per form, forms run 4 at a time
N=$1; export N; cd "$(dirname "$0")/q" || exit 1
one(){ out=$(timeout 60 "$N" --load "$1.lsp" 2>&1); rc=$?; printf 'rc=%s | %s | %s\n' "$rc" "$1" "$(printf %s "$out" | tr '\n' ' ' | cut -c1-150)"; }
export -f one
ls ./*.lsp | sed 's#^\./##; s#\.lsp$##' | sort | xargs -P 4 -I{} bash -c 'one {}' | sort -t'|' -k2
