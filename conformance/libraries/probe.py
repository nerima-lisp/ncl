"""Load library sources form by form and list the top-level forms NCL rejects.

usage: python3 -I -B probe.py <ncl> <cache> <outdir> <library>...
"""

import importlib.util
import json
import pathlib
import re
import subprocess
import sys
import tempfile

LIMIT = 10

A1 = ("package definitions binding strings conditions symbols macros functions lists types io "
      "hash-tables control-flow arrays sequences numbers features").split()
BABEL = ("packages encodings enc-ascii enc-ebcdic enc-ebcdic-int iso-2022-jp-constants enc-iso-2022-jp "
         "enc-iso-8859 enc-unicode enc-cp437 enc-cp1250 enc-cp1251 enc-cp1252 enc-cp1253 enc-cp1254 "
         "enc-cp1255 enc-cp1256 enc-cp1257 enc-cp1258 jpn-table enc-jpn enc-gbk enc-koi8 enc-ksc-5601 "
         "external-format strings gbk-map sharp-backslash").split()
FLEXI = ("packages mapping ascii koi8-r mac iso-8859 enc-cn-tbl code-pages specials util conditions "
         "external-format length encode decode in-memory stream output input io strings").split()
PPCRE = ("packages specials util errors charset charmap chartest lexer parser regex-class "
         "regex-class-util convert optimize closures repetition-closures scanner api").split()

ORDER = {
    "asdf": ([], ["asdf"]),
    "alexandria": ([], [f"alexandria-1/{n}" for n in A1]
                   + [f"alexandria-2/{n}" for n in "package arrays control-flow sequences lists".split()]),
    "closer-mop": ([], ["closer-mop-packages", "closer-mop-shared"]),
    "trivial-gray-streams": ([], ["package", "streams"]),
    "trivial-backtrace": ([], ["dev/packages", "dev/utilities", "dev/backtrace", "dev/map-backtrace",
                               "dev/fallback"]),
    "cl-ppcre": ([], PPCRE),
    "babel": (["alexandria"], [f"src/{n}" for n in BABEL]),
    "flexi-streams": (["trivial-gray-streams"], FLEXI),
    "cl-fad": (["alexandria"], ["packages", "fad", "path", "temporary-files"]),
}


def forms(text):
    """Return (line, source) chunks, one per top-level form."""
    starts, depth, i, line, pending = [], 0, 0, 1, False
    while i < len(text):
        c = text[i]
        bol = i == 0 or text[i - 1] == "\n"
        if depth == 0 and bol and (c == "(" or text.startswith(("#+", "#-"), i)):
            if not pending:
                starts.append((i, line))
            pending = c != "("
        if text.startswith("#|", i):
            end = text.find("|#", i + 2)
            line += text.count("\n", i, end)
            i = end + 2
            continue
        if text.startswith("#\\", i):
            i += 3
            continue
        if c == ";":
            i = text.find("\n", i)
            if i < 0:
                break
            continue
        if c == '"' or c == "|":
            j = i + 1
            while text[j] != c:
                j += 2 if text[j] == "\\" else 1
            line += text.count("\n", i, j)
            i = j + 1
            continue
        if c == "(":
            depth += 1
            if depth == 1 and not text[:i].rstrip().endswith(("#+", "#-")):
                pending = False
        elif c == ")":
            depth -= 1
        elif c == "\n":
            line += 1
        i += 1
    bounds = [s for s, _ in starts] + [len(text)]
    return [(starts[k][1], text[bounds[k]:bounds[k + 1]]) for k in range(len(starts))]


def main():
    ncl, cache, out = str(pathlib.Path(sys.argv[1]).resolve()), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]).resolve()
    spec = importlib.util.spec_from_file_location("load", pathlib.Path(__file__).with_name("load.py"))
    load = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(load)
    src = pathlib.Path(tempfile.mkdtemp())
    asdf, _ = load.unpack(cache, load.manifest(), src)
    (src / "asdf" / "root").mkdir(parents=True)
    (src / "asdf" / "root" / "asdf.lisp").write_bytes(asdf.read_bytes())
    out.mkdir(parents=True, exist_ok=True)
    skipped = {}
    report = {}
    for library in sys.argv[4:]:
        deps, names = ORDER[library]
        found = report[library] = []
        for _ in range(LIMIT + 1):
            paths, index = [], []
            for owner in [*deps, library]:
                root = next((src / owner).iterdir())
                for name in ORDER[owner][1]:
                    chunks = []
                    for line, chunk in forms((root / f"{name}.lisp").read_text(encoding="utf-8")):
                        key = (owner, name, line)
                        if key in skipped:
                            continue
                        chunks.append(f'(cl:write-line "@@{len(index)}")\n{chunk}\n')
                        index.append((key, chunk))
                    path = out / f"{owner}--{name.replace('/', '--')}.lisp"
                    path.write_text("".join(chunks), encoding="utf-8")
                    paths.append(path)
            driver = "(progn " + " ".join(f'(load "{p}")' for p in paths) + ' (cl:write-line "@@done"))'
            try:
                done = subprocess.run([ncl, "--eval", driver], capture_output=True, timeout=120,
                                      stdin=subprocess.DEVNULL, cwd=out, check=False)
                stdout = done.stdout.decode("utf-8", "replace")
                error = done.stderr.decode("utf-8", "replace").strip().splitlines()
                code, error = done.returncode, (error[0] if error else "")
            except subprocess.TimeoutExpired as expired:
                stdout, code, error = (expired.stdout or b"").decode("utf-8", "replace"), -1, "timeout"
            if "@@done" in stdout:
                break
            marks = re.findall(r"@@(\d+)", stdout)
            if not marks:
                found.append({"file": None, "exit": code, "error": error or "no marker reached"})
                break
            key, chunk = index[int(marks[-1])]
            skipped[key] = True
            found.append({"library": key[0], "file": key[1], "line": key[2], "exit": code,
                          "error": error[:200], "form": " ".join(chunk.split())[:160]})
            if len(found) >= LIMIT:
                break
        print(library, json.dumps(found, ensure_ascii=False, indent=1), flush=True)
    (out / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
