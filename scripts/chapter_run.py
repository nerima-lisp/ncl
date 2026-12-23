import csv, re, selectors, subprocess, sys, time, json, os
chapter, ncl, root, tsv, out = sys.argv[1:6]
tag = chapter.replace('/', '-')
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
results = {}
todo = names[:]
runs = 0
while todo:
    runs += 1
    drv = os.path.join(out, f'driver-{tag}.lsp')
    with open(drv, 'w') as f:
        f.write('(declaim (optimize (safety 3)))\n(load "gclload1.lsp")\n(in-package :cl-test)\n' + load_forms())
        f.write('(format t "~&@@LOADED~%")\n')
        for n in todo:
            f.write('(progn (format t "~&@@BEGIN ~A~%%" %s) (finish-output)\n' % lit(n))
            f.write('  (let* ((s (find-symbol %s "CL-TEST"))\n' % lit(n))
            f.write('         (r (cond ((not (and s (gethash s regression-test::*entries-table*))) "MISSING")\n')
            f.write('                  ((handler-case (regression-test:do-test s) (error (c) (format t "~&~A~%" c) nil)) "PASS")\n')
            f.write('                  (t "FAIL"))))\n')
            f.write('    (format t "~&@@END ~A~%" r) (finish-output)))\n')
    p = subprocess.Popen([ncl, '--load', drv], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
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
        print('LOAD FAILED', why, p.returncode); print('\n'.join(tail)); break
    if cur is not None:
        results[cur] = (why or f'crash{p.returncode}', '\n'.join(text + tail[-5:])[:1500])
    done = [n for n in todo if n in results]
    if not done:
        print('NO PROGRESS', why, p.returncode); print('\n'.join(tail)); break
    todo = [n for n in todo if n not in results]
    if runs > len(names): print('TOO MANY RESTARTS', len(todo)); break
json.dump(results, open(os.path.join(out, f'{tag}.json'), 'w'), indent=1)
from collections import Counter
print(chapter, 'selected', len(names), 'ran', len(results), 'runs', runs, dict(Counter(v[0] for v in results.values())))
