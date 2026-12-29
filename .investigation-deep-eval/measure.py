import json
import os
import resource
import subprocess
import sys

depth = int(sys.argv[1])
binaries = sys.argv[2:]
wraps = ["(list 'progn x)", "(list '+ x 1)", "(list 'if x 1 2)"]
bodies = ["(eval x)", "(compile nil (list 'lambda () x))"]
for wrap in wraps:
    for body in bodies:
        for binary in binaries:
            form = f"(handler-case (let ((x 1)) (dotimes (i {depth}) (setq x {wrap})) (progn {body} :returned)) (storage-condition () :caught))"
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            try:
                env = os.environ.copy()
                env['LLVM_PROFILE_FILE'] = '.investigation-deep-eval/profile-%p.profraw'
                result = subprocess.run([binary, "--eval", form], capture_output=True, text=True, timeout=300, env=env)
                after = resource.getrusage(resource.RUSAGE_CHILDREN)
                print(json.dumps({"binary": binary, "depth": depth, "wrap": wrap, "body": body, "cpu": after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime, "exit": result.returncode, "stdout": result.stdout.strip(), "stderr": result.stderr[-1000:]}), flush=True)
            except subprocess.TimeoutExpired:
                print(json.dumps({"binary": binary, "depth": depth, "wrap": wrap, "body": body, "timeout": True}), flush=True)
