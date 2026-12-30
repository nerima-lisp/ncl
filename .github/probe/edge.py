import subprocess, sys
ncl = sys.argv[1]
D = "/tmp/ncl-probe/"
MACRO = "(defmacro deep (n) (let ((x 1)) (dotimes (i n) (setq x (list 'identity x))) x))\n"
def run(path):
    r = subprocess.run([ncl, "--load", path], capture_output=True, text=True, timeout=60)
    return r.returncode, (r.stdout + r.stderr)[-160:].replace("\n", " | ")
def depth_case(n):
    open(D + "e.lisp", "w").write(MACRO + "(deep %d)\n" % n)
    return run(D + "e.lisp")
lo, hi = 1000, 200000
while hi - lo > 1:
    mid = (lo + hi) // 2
    if depth_case(mid)[0] == 0: lo = mid
    else: hi = mid
print("max accepted", lo, depth_case(lo), depth_case(hi))
results = {}
for n in range(lo - 40, lo + 1):
    code, tail = depth_case(n)
    results.setdefault(code, []).append(n)
print({k: (min(v), max(v), len(v)) for k, v in results.items()})
for inner in (100, 500, 1000, lo - 5):
    open(D + "inner.lisp", "w").write("(deep %d)\n" % inner)
    codes = {}
    for offset in (100, 500, 1000, 2000, 4000, 8000, 12000, 16000, 24000, 32000, 48000, 64000):
        open(D + "outer.lisp", "w").write(MACRO + "(defun r (n) (if (= n 0) (load \"%sinner.lisp\") (let ((v (r (- n 1)))) v)))\n(r %d)\n" % (D, offset))
        code, tail = run(D + "outer.lisp")
        codes.setdefault((code, tail[-70:]), []).append(offset)
    print("inner", inner, codes)
import glob, os
def backtrace(path):
    r = subprocess.run(["gdb", "-batch", "-ex", "run", "-ex", "bt 40", "--args", ncl, "--load", path], capture_output=True, text=True, timeout=300)
    print(r.stdout[-6000:])
open(D + "e.lisp", "w").write(MACRO + "(deep %d)\n" % (lo + 1))
if run(D + "e.lisp")[0] < 0:
    backtrace(D + "e.lisp")
