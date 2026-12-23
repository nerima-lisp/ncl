"""Find the top-level forms NCL fails on, by bisecting load prefixes."""
import os
import pathlib
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, "scripts/tests")
from test_library_load import load  # noqa: E402

TOKEN = re.compile(
    r'#\\.|"(?:\\.|[^"\\])*"|;[^\n]*|#\|(?:(?!\|#).)*\|#|\|[^|]*\||\\.|[()]', re.S)


def forms(path):
    """(line, text) for each top-level list, cut after its closing paren."""
    text = path.read_text(encoding="utf-8", errors="replace")
    depth, previous, found = 0, 0, []
    for token in TOKEN.finditer(text):
        if token.group() == "(":
            if depth == 0:
                line = text.count("\n", 0, token.start()) + 1
            depth += 1
        elif token.group() == ")":
            depth -= 1
            if depth == 0:
                found.append((line, text[previous:token.end()]))
                previous = token.end()
    return found


def run(ncl, form):
    try:
        done = subprocess.run([str(ncl), "--eval", form], capture_output=True,
                              stdin=subprocess.DEVNULL, timeout=300)
    except subprocess.TimeoutExpired:
        return -1, "timeout"
    return done.returncode, (done.stdout + done.stderr).decode("utf-8", "replace")[-600:]


def attempt(ncl, chunks):
    """Load the chunks, one file per source file."""
    with tempfile.TemporaryDirectory() as directory:
        files = {}
        for name, _, text in chunks:
            files.setdefault(name, []).append(text)
        loads = []
        for index, (name, texts) in enumerate(files.items()):
            path = pathlib.Path(directory) / f"{index}-{pathlib.Path(name).name}"
            path.write_text("\n".join(texts) + "\n", encoding="utf-8")
            loads.append(f'(load "{path}")')
        return run(ncl, f"(progn {' '.join(loads)} (values))")


def report(ncl, title, root, paths, limit):
    chunks = [(str(p.relative_to(root)), line, text) for p in paths for line, text in forms(p)]
    print(f"== {title}: {len(paths)} files, {len(chunks)} forms", flush=True)
    for _ in range(limit):
        code, output = attempt(ncl, chunks)
        if code == 0:
            print("   the remaining forms load", flush=True)
            return
        low, high = 0, len(chunks)
        while high - low > 1:
            middle = (low + high) // 2
            if attempt(ncl, chunks[:middle])[0] == 0:
                low = middle
            else:
                high = middle
        name, line, text = chunks[high - 1]
        code, output = attempt(ncl, chunks[:high])
        print(f"-- FAIL {name}:{line} exit {code}\n{text.strip()[:400]}\n>> {output.strip()}",
              flush=True)
        del chunks[high - 1]
    print("   stopped at the failure limit", flush=True)


def main():
    cache = pathlib.Path(sys.argv[1])
    ncl = pathlib.Path("target/release/ncl").resolve()
    tree = pathlib.Path(tempfile.mkdtemp())
    asdf, _ = load.unpack(cache, load.manifest(), tree)

    def one(pattern):
        found = sorted(tree.rglob(pattern))
        if len(found) != 1:
            raise SystemExit(f"{pattern}: {found}")
        return found[0]

    global_vars = one("global-vars.lisp")
    garbage = one("trivial-garbage.lisp")
    threads = one("bordeaux-threads.asd").parent
    report(ncl, "asdf", asdf.parent, [asdf], 3)
    report(ncl, "global-vars", tree, [global_vars], 4)
    report(ncl, "trivial-garbage (patched)", tree, [garbage], 6)
    names = ("apiv1/pkgdcl apiv1/bordeaux-threads apiv1/impl-ncl apiv1/default-implementations "
             "apiv2/pkgdcl apiv2/bordeaux-threads apiv2/timeout-interrupt apiv2/impl-ncl "
             "apiv2/atomics apiv2/api-locks apiv2/api-threads apiv2/api-semaphores "
             "apiv2/api-condition-variables").split()
    report(ncl, "bordeaux-threads (patched, without alexandria)", tree,
           [global_vars] + [threads / f"{name}.lisp" for name in names], 10)
    for form in (
        "(let ((m (ncl-threads::mutex-make \"m\" nil))) (print (list "
        "(ncl-threads::mutex-try-lock m) (ncl-threads::mutex-try-lock m) "
        "(ncl-threads::mutex-lock m 0) (ncl-threads::mutex-unlock m))))",
        "(print (ncl-gc::hash-table-weakness (make-hash-table :weakness :key)))",
        "(print (ncl-gc::hash-table-weakness (make-hash-table)))",
    ):
        code, output = run(ncl, form)
        print(f"== builtin exit {code}: {form}\n>> {output.strip()}", flush=True)


if __name__ == "__main__":
    main()
