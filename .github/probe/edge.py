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
def backtrace(path):
    r = subprocess.run(["gdb", "-batch", "-ex", "run", "-ex", "bt 40", "--args", ncl, "--load", path], capture_output=True, text=True, timeout=300)
    print(r.stdout[-6000:])
for n in (4000, 4700, 4800, 5000, 5400, 5600, 6000, 7000, 8000, 10000, 20000, 50000, 100000, 200000, 400000):
    try:
        code, tail = depth_case(n)
    except subprocess.TimeoutExpired:
        print("depth", n, "timeout", flush=True)
        continue
    print("depth", n, code, tail[-90:], flush=True)
    if code < 0:
        backtrace(D + "e.lisp")
