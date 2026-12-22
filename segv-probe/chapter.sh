#!/usr/bin/env bash
# usage: chapter.sh <ncl> <ansi root> <tsv> <out> <orig|pkgfirst> <chapter>; one chapter in 4 shards
set -u
H=$(cd "$(dirname "$0")" && pwd); N=$1; A=$2; T=$3; C=$6; O=$4/$6-$5; mkdir -p "$O"
cp "$H/chapter_run.py" "$O/run.py"
if [ "$5" = pkgfirst ]; then
  python3 - "$O/run.py" <<'P'
import sys
s = open(sys.argv[1]).read()
a = '(load "gclload1.lsp")\\n(load "%s/load.lsp")\\n(in-package :cl-test)\\n'
assert s.count(a) == 1
open(sys.argv[1], 'w').write(s.replace(a, '(load "gclload1.lsp")\\n(in-package :cl-test)\\n(load "%s/load.lsp")\\n'))
P
fi
for k in 0 1 2 3; do
  mkdir -p "$O/o$k"; cp -R "$A" "$O/a$k"
  awk -F'\t' -v k=$k -v c="$C" 'NR==1{print;next} $2==c{if(n++%4==k)print}' "$T" > "$O/s$k.tsv"
  python3 "$O/run.py" "$C" "$N" "$O/a$k" "$O/s$k.tsv" "$O/o$k" > "$O/log$k" 2>&1 &
done
wait; tail -n 2 "$O"/log?
python3 - "$O" <<'P'
import collections, glob, json, sys
rows = {}
for f in glob.glob(sys.argv[1] + '/o?/*.json'):
    rows.update(json.load(open(f)))
json.dump(rows, open(sys.argv[1] + '/all.json', 'w'), indent=1)
print('TOTAL', len(rows), dict(collections.Counter(v[0] for v in rows.values())))
print('CRASHED', sorted((v[0], k) for k, v in rows.items() if v[0].startswith(('crash', 'time')))[:60])
P
