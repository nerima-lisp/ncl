import json
import os
import subprocess

cases = [
    ("(list 'progn x)", "(eval x)", (3474, 3559)),
    ("(list 'progn x)", "(compile nil (list 'lambda () x))", (3473, 3557)),
    ("(list '+ x 1)", "(eval x)", (4469, 4430)),
    ("(list '+ x 1)", "(compile nil (list 'lambda () x))", (4467, 4428)),
    ("(list 'if x 1 2)", "(eval x)", (4353, 4549)),
    ("(list 'if x 1 2)", "(compile nil (list 'lambda () x))", (4352, 4547)),
]
binaries = ('target/debug/ncl', 'target/llvm-cov-target/debug/ncl')
env = os.environ.copy()
env['LLVM_PROFILE_FILE'] = '.investigation-deep-eval/profile-%p.profraw'
for wrap, body, edges in cases:
    for delta in (-64, -1, 0, 64):
        for repeat in range(5):
            for binary, edge in zip(binaries, edges):
                depth = edge + delta
                form = f"(handler-case (let ((x 1)) (dotimes (i {depth}) (setq x {wrap})) (progn {body} :returned)) (storage-condition () :caught))"
                result = subprocess.run([binary, '--eval', form], capture_output=True, text=True, timeout=300, env=env)
                record = {'binary': binary, 'wrap': wrap, 'body': body, 'depth': depth, 'repeat': repeat, 'exit': result.returncode, 'stdout': result.stdout.strip(), 'stderr': result.stderr[-1000:]}
                print(json.dumps(record), flush=True)
                if result.returncode != 0 or result.stdout.strip() not in (':CAUGHT', ':RETURNED'):
                    raise RuntimeError(record)
