import json
import resource
import select
import subprocess
import sys

binary, depth, wrap, body = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
mark = lambda name: f'(write-line "{name}") (finish-output) (read-char)'
form = f"(let ((x 1)) {mark('START')} (dotimes (i {depth}) (setq x {wrap})) {mark('BUILT')} (let ((answer (handler-case (progn {body} :returned) (storage-condition () :caught)))) {mark('CAUGHT')} answer))"
before = resource.getrusage(resource.RUSAGE_CHILDREN)
child = subprocess.Popen([binary, '--eval', form], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
marks = {}
ps_cpu = 0.0
try:
    for name in ('START', 'BUILT', 'CAUGHT'):
        ready, _, _ = select.select([child.stdout], [], [], 300)
        if not ready:
            raise TimeoutError(name)
        line = child.stdout.readline().strip()
        if line != name:
            raise ValueError(f'expected {name}, got {line}')
        ps_before = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu = subprocess.run(['ps', '-p', str(child.pid), '-o', 'time='], capture_output=True, text=True, check=True).stdout.strip()
        ps_after = resource.getrusage(resource.RUSAGE_CHILDREN)
        ps_cpu += ps_after.ru_utime + ps_after.ru_stime - ps_before.ru_utime - ps_before.ru_stime
        total = 0.0
        for part in cpu.split(':'):
            total = 60 * total + float(part)
        marks[name] = total
        child.stdin.write('\n')
        child.stdin.flush()
    stdout, stderr = child.communicate(timeout=300)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    print(json.dumps({'binary': binary, 'depth': depth, 'wrap': wrap, 'body': body, 'marks': marks, 'stdout': stdout.strip(), 'stderr': stderr[-1000:], 'exit': child.returncode, 'cpu': after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime - ps_cpu}), flush=True)
except Exception:
    child.kill()
    child.communicate()
    raise
