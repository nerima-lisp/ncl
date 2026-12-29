import json
import os
import subprocess
import sys

wraps = ["(list 'progn x)", "(list '+ x 1)", "(list 'if x 1 2)"]
bodies = ["(eval x)", "(compile nil (list 'lambda () x))"]
env = os.environ.copy()
env['LLVM_PROFILE_FILE'] = '.investigation-deep-eval/profile-%p.profraw'

def caught(binary, depth, wrap, body):
    form = f"(handler-case (let ((x 1)) (dotimes (i {depth}) (setq x {wrap})) (progn {body} :returned)) (storage-condition () :caught))"
    result = subprocess.run([binary, '--eval', form], capture_output=True, text=True, timeout=300, env=env)
    if result.returncode != 0 or result.stdout.strip() not in (':CAUGHT', ':RETURNED'):
        raise RuntimeError((binary, depth, wrap, body, result.returncode, result.stdout, result.stderr[-1000:]))
    return result.stdout.strip() == ':CAUGHT'

for wrap in wraps:
    for body in bodies:
        for binary in sys.argv[1:]:
            low, high = 0, 200000
            if caught(binary, low, wrap, body) or not caught(binary, high, wrap, body):
                print(json.dumps({'binary': binary, 'wrap': wrap, 'body': body, 'boundary': 'not bracketed'}), flush=True)
                continue
            while high - low > 1:
                middle = (low + high) // 2
                if caught(binary, middle, wrap, body):
                    high = middle
                else:
                    low = middle
            print(json.dumps({'binary': binary, 'wrap': wrap, 'body': body, 'returned_depth': low, 'caught_depth': high, 'assumption': 'monotonic'}), flush=True)
