import json
import os
import resource
import subprocess
import sys


WRAPS = ["(list 'progn x)", "(list '+ x 1)", "(list 'if x 1 2)"]
BODIES = ["(eval x)", "(compile nil (list 'lambda () x))"]
DEPTH = 500_000


def caught(body):
    return f"(handler-case {body} (storage-condition () :caught))"


def nested(wrap, body, depth):
    return caught(f"(let ((x 1)) (dotimes (i {depth}) (setq x {wrap})) "
                  f"(progn {body} :returned))")


def measure(binary, label, form, expected_status, expected_stdout):
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    result = subprocess.run([binary, "--eval", form], capture_output=True, text=True)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    row = {"label": label, "user": after.ru_utime - before.ru_utime,
           "system": after.ru_stime - before.ru_stime, "status": result.returncode,
           "stdout": result.stdout.strip(), "stderr": result.stderr[-1000:]}
    row["cpu"] = row["user"] + row["system"]
    print(json.dumps(row), flush=True)
    if result.returncode != expected_status or result.stdout.strip() != expected_stdout:
        raise RuntimeError(f"unexpected result for {label}")
    return row["cpu"]


def main():
    slowest = None
    for mode in ["plain", "instrumented"]:
        binary = f"target/{mode}/debug/ncl"
        for wrap in WRAPS:
            for body in BODIES:
                label = f"{mode} depth={DEPTH} {wrap} {body}"
                cpu = measure(binary, label, nested(wrap, body, DEPTH), 0, ":CAUGHT")
                if mode == "instrumented" and (slowest is None or cpu > slowest[0]):
                    slowest = (cpu, wrap, body)
        measure(binary, f"{mode} recursive macro eval",
                caught("(progn (defmacro m () '(list (m))) (eval '(m)))"), 0, ":CAUGHT")
        measure(binary, f"{mode} recursive macro top level",
                caught("(progn (defmacro m () '(list (m))) (m))"), 1, "")

    _, wrap, body = slowest
    for mode in ["plain", "instrumented"]:
        binary = f"target/{mode}/debug/ncl"
        for depth in [0, 50_000, 100_000, 250_000, DEPTH]:
            measure(binary, f"{mode} build-only depth={depth} {wrap}",
                    nested(wrap, "nil", depth), 0, ":RETURNED")
            if depth:
                form = nested(wrap, body, depth)
                before = resource.getrusage(resource.RUSAGE_CHILDREN)
                result = subprocess.run([binary, "--eval", form], capture_output=True, text=True)
                after = resource.getrusage(resource.RUSAGE_CHILDREN)
                row = {"label": f"{mode} scaling depth={depth} {wrap} {body}",
                       "user": after.ru_utime - before.ru_utime,
                       "system": after.ru_stime - before.ru_stime,
                       "status": result.returncode, "stdout": result.stdout.strip(),
                       "stderr": result.stderr[-1000:]}
                row["cpu"] = row["user"] + row["system"]
                print(json.dumps(row), flush=True)
                if result.returncode != 0 or row["stdout"] not in (":CAUGHT", ":RETURNED"):
                    raise RuntimeError(f"unexpected scaling result: {row}")

    form = nested(wrap, body, DEPTH)
    perf = subprocess.run(["perf", "record", "-F", "99", "-g", "--call-graph", "dwarf",
                           "-o", "/tmp/ctlstack-perf.data", "--",
                           "target/instrumented/debug/ncl", "--eval", form],
                          capture_output=True, text=True) if os.path.exists("/usr/bin/perf") else None
    if perf is None or perf.returncode:
        print(f"perf unavailable: {None if perf is None else perf.stderr[-2000:]}", flush=True)
        return
    subprocess.run(["perf", "report", "-i", "/tmp/ctlstack-perf.data", "--stdio",
                    "--no-children", "--sort", "symbol", "--percent-limit", "0.5"], check=True)
    subprocess.run(["perf", "report", "-i", "/tmp/ctlstack-perf.data", "--stdio",
                    "--children", "--sort", "symbol", "--percent-limit", "1"], check=True)


if __name__ == "__main__":
    main()
