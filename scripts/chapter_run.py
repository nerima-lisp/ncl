import csv, selectors, shutil, subprocess, sys, tempfile, json, os
from concurrent.futures import ThreadPoolExecutor
from ansi_test_inclusion import POLICIES
DEFAULT_POLICY = 'safety-3'
chapter, ncl, root, tsv, out, policy = (sys.argv[1:] + [DEFAULT_POLICY])[:6]
if policy not in POLICIES: sys.exit(f'unknown policy {policy!r}; expected one of {", ".join(POLICIES)}')
tag = chapter.replace('/', '-') + ('' if policy == DEFAULT_POLICY else f'-{policy}')
names = [r['name'] for r in csv.DictReader(open(tsv), delimiter='\t') if r['chapter'] == chapter]
def lit(s): return '"' + s.replace('\\', '\\\\').replace('"', '\\"') + '"'
def load_forms():
    parent, leaf = os.path.split(chapter)
    if not parent:
        return '(load "%s/load.lsp")\n' % chapter
    # A nested chapter's load.lsp names files relative to its parent, whose own
    # load.lsp loads the auxiliary files and binds the defaults to that directory.
    with open(os.path.join(root, parent, 'load.lsp')) as f:
        aux = ''.join(line for line in f if line.startswith('(compile-and-load* '))
    return aux + ('(let ((*default-pathname-defaults* (make-pathname :name nil :type nil :version nil\n'
                  '                                      :defaults (truename "%s/load.lsp"))))\n'
                  '  (load "%s/load.lsp"))\n') % (parent, leaf)
def run_group(index, group, tree):
    results = {}
    messages = []
    todo = group[:]
    runs = 0
    while todo:
        runs += 1
        drv = os.path.join(out, f'driver-{tag}-{index}.lsp')
        with open(drv, 'w') as f:
            f.write(POLICIES[policy] + '\n(load "gclload1.lsp")\n(in-package :cl-test)\n' + load_forms())
            f.write('(format t "~&@@LOADED~%")\n')
            for n in todo:
                f.write('(progn (format t "~&@@BEGIN ~A~%%" %s) (finish-output)\n' % lit(n))
                f.write('  (let* ((s (find-symbol %s "CL-TEST"))\n' % lit(n))
                f.write('         (r (cond ((not (and s (gethash s regression-test::*entries-table*))) "MISSING")\n')
                f.write('                  ((handler-case (let ((*default-pathname-defaults* regression-test::*sandbox-path*))\n')
                f.write('                                   (regression-test:do-test s))\n')
                f.write('                     (error (c) (format t "~&~A~%" c) nil)) "PASS")\n')
                f.write('                  (t "FAIL"))))\n')
                f.write('    (format t "~&@@END ~A~%" r) (finish-output)))\n')
        p = subprocess.Popen([ncl, '--load', drv], cwd=tree, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        sel = selectors.DefaultSelector(); sel.register(p.stdout, selectors.EVENT_READ)
        buf = b''; cur = None; text = []; loaded = False; why = None; tail = []
        while True:
            if not sel.select(120 if not loaded else 30):
                why = 'timeout'; p.kill(); break
            chunk = os.read(p.stdout.fileno(), 65536)
            if not chunk: break
            buf += chunk
            *lines, buf = buf.split(b'\n')
            for line in lines:
                line = line.decode('utf-8', 'replace')
                tail = (tail + [line])[-15:]
                if line == '@@LOADED': loaded = True
                elif line.startswith('@@BEGIN '): cur = line[8:]; text = []
                elif line.startswith('@@END '):
                    results[cur] = (line[6:], '\n'.join(text)[:1500]); cur = None
                elif cur is not None and len(text) < 60: text.append(line[:300])
        p.wait()
        if not loaded:
            messages.append(f'LOAD FAILED {why} {p.returncode}\n' + '\n'.join(tail)); break
        if cur is not None:
            results[cur] = (why or f'crash{p.returncode}', '\n'.join(text + tail[-5:])[:1500])
        done = [n for n in todo if n in results]
        if not done:
            messages.append(f'NO PROGRESS {why} {p.returncode}\n' + '\n'.join(tail)); break
        todo = [n for n in todo if n not in results]
        if runs > len(group): messages.append(f'TOO MANY RESTARTS {len(todo)}'); break
    return results, runs, messages
size, extra = divmod(len(names), os.cpu_count())
groups = []
start = 0
for index in range(os.cpu_count()):
    end = start + size + (index < extra)
    if end > start: groups.append(names[start:end])
    start = end
results = {}
runs = 0
with tempfile.TemporaryDirectory() as scratch:
    trees = [shutil.copytree(root, os.path.join(scratch, str(index)), symlinks=True)
             for index in range(len(groups))]
    with ThreadPoolExecutor(max_workers=os.cpu_count()) as pool:
        for group_results, group_runs, messages in pool.map(run_group, range(len(groups)), groups, trees):
            results.update(group_results)
            runs += group_runs
            for message in messages: print(message)
json.dump(results, open(os.path.join(out, f'{tag}.json'), 'w'), indent=1)
from collections import Counter
print('policy', policy)
print(chapter, 'selected', len(names), 'ran', len(results), 'runs', runs, dict(Counter(v[0] for v in results.values())))
