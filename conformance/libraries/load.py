#!/usr/bin/env python3
"""Fetch the pinned ASDF and libraries, and record which of them NCL can load.

`fetch` needs the network. `run` writes the JSON that scripts/gates/m1_gate.py
reads; a library that fails to load is a recorded result, not a runner error.
`files` does not use ASDF: it loads each source file of each pinned project in
the order its .asd gives, one top-level form at a time, and writes every failing
form to a separate report that no gate reads.
"""

import argparse
import hashlib
import io
import json
import os
import pathlib
import re
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request

MANIFEST = pathlib.Path(__file__).with_name("sources.json")
ROOT = MANIFEST.resolve().parents[2]


def manifest():
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


def verified(path, sha256):
    """Return the bytes of a fetched file, refusing any that differ from the pin."""
    data = path.read_bytes()
    actual = hashlib.sha256(data).hexdigest()
    if actual != sha256:
        raise ValueError(f"{path}: sha256 {actual} differs from pinned {sha256}")
    return data


def download(url, sha256, target):
    if not target.exists():
        request = urllib.request.Request(url, headers={"User-Agent": "library-load-runner"})
        partial = target.with_name(target.name + ".partial")
        with urllib.request.urlopen(request, timeout=120) as response:
            partial.write_bytes(response.read())
        verified(partial, sha256)
        partial.replace(target)
    verified(target, sha256)


def asdf_path(cache, pins):
    return cache / f"asdf-{pins['asdf']['sha256']}.lisp"


def archive_path(cache, name, pin):
    return cache / f"{name}-{pin['sha256']}.tar.gz"


def archives(pins):
    return {**pins["libraries"], **pins["dependencies"]}


def fetch(cache, pins):
    cache.mkdir(parents=True, exist_ok=True)
    download(pins["asdf"]["url"], pins["asdf"]["sha256"], asdf_path(cache, pins))
    for name, pin in archives(pins).items():
        download(pin["url"], pin["sha256"], archive_path(cache, name, pin))


def apply_patch(tree, patch):
    """Apply one pinned patch, refusing any file that differs before or after it."""
    diff = str(ROOT / patch["path"])

    def git_apply(*options):
        return subprocess.run(["git", "apply", *options, diff], cwd=tree, capture_output=True,
                              text=True, check=True).stdout

    touched = {line.split("\t", 2)[2] for line in git_apply("--numstat").splitlines()}
    if touched != set(patch["files"]):
        raise ValueError(f"{diff}: changes {sorted(touched)}, pinned {sorted(patch['files'])}")
    for name, pin in patch["files"].items():
        if pin["before"] is not None:
            verified(tree / name, pin["before"])
        elif (tree / name).exists():
            raise ValueError(f"{tree / name}: exists, pinned as added by {diff}")
    git_apply()
    for name, pin in patch["files"].items():
        verified(tree / name, pin["after"])


def unpack(cache, pins, tree):
    """Fill the empty directory `tree` from the cache, checking every pin again."""
    needed = [asdf_path(cache, pins), *(archive_path(cache, n, p) for n, p in archives(pins).items())]
    missing = [str(path) for path in needed if not path.exists()]
    if missing:
        raise ValueError(f"run `fetch` first; missing {missing[0]}")
    asdf = tree / "asdf.lisp"
    asdf.write_bytes(verified(needed[0], pins["asdf"]["sha256"]))
    if "patch" in pins["asdf"]:
        apply_patch(tree, pins["asdf"]["patch"])
    registry = []
    for name, pin in archives(pins).items():
        data = verified(archive_path(cache, name, pin), pin["sha256"])
        with tarfile.open(fileobj=io.BytesIO(data)) as tar:
            tar.extractall(tree / name, filter="data")
        if "patch" in pin:
            apply_patch(tree / name, pin["patch"])
        registry.append(tree / name)
    return asdf, registry


def lisp_string(path):
    return '"' + str(path).replace("\\", "\\\\").replace('"', '\\"') + '"'


def first_line(*streams):
    for stream in streams:
        for line in stream.decode("utf-8", "replace").splitlines():
            if line.strip():
                return line.strip()[:500]
    return ""


def environment(home, registry):
    return {
        "PATH": os.environ.get("PATH", os.defpath),
        "HOME": home,
        "XDG_CACHE_HOME": f"{home}/cache",
        "CL_SOURCE_REGISTRY": "(:source-registry "
        + " ".join(f"(:tree {lisp_string(f'{path}/')})" for path in registry)
        + " :ignore-inherited-configuration)",
    }


def evaluate(ncl, form, registry, timeout):
    """Run one form in a fresh NCL with a private home and a minimal environment."""
    with tempfile.TemporaryDirectory() as home:
        env = environment(home, registry)
        try:
            done = subprocess.run([str(ncl), "--eval", form], cwd=home, env=env, capture_output=True,
                                  stdin=subprocess.DEVNULL, timeout=timeout, check=False)
        except subprocess.TimeoutExpired:
            return {"status": "failed", "detail": f"timeout after {timeout} s"}, ""
    output = done.stdout.decode("utf-8", "replace").strip()
    if done.returncode == 0:
        return {"status": "passed", "detail": ""}, output
    lines = done.stderr.decode("utf-8", "replace").splitlines()
    print("\n".join(lines[-250:]), file=sys.stderr)
    plain = "\n".join(line for line in lines if line.startswith("ncl:")).encode()
    detail = first_line(plain or done.stderr, done.stdout) or f"exit {done.returncode}"
    return {"status": "failed", "detail": detail}, output


TOKEN = re.compile(
    r"""(?P<skip>\s+|;[^\n]*|\#\|.*?\|\#)
    |(?P<open>(?:\#\d*)?\()
    |(?P<close>\))
    |(?P<condition>\#[+-])
    |(?P<prefix>\#'|'|`|,@?|\#\.|\#[pPcCsS](?=["(])|\#\d*[aA](?=\())
    |(?P<string>"(?:\\.|[^"\\])*")
    |(?P<atom>(?:\#\\.|\\.|\|(?:\\.|[^|\\])*\||[^\s()"';`,|\\])+)""",
    re.S | re.X)


class String(str):
    """A Lisp string, told apart from a symbol."""


def holds(expression, features):
    """Whether a feature expression is true. An unknown operator is false."""
    if not isinstance(expression, list):
        return bare_name(expression) in features
    operator, *operands = expression
    operator = bare_name(operator)
    if operator == "not":
        return not holds(operands[0], features)
    if operator in ("and", "or"):
        return {"and": all, "or": any}[operator](holds(each, features) for each in operands)
    return False


def bare_name(datum):
    """A system, component or symbol designator as ASDF compares it."""
    return str(datum) if isinstance(datum, String) else datum.split(":")[-1].lower()


END = object()


def token_at(text, position):
    while position < len(text):
        found = TOKEN.match(text, position)
        if found is None:
            raise ValueError(f"unreadable text: {text[position:position + 40]!r}")
        if found.lastgroup != "skip":
            return found
        position = found.end()
    return None


def read_datum(text, position, features):
    """The next datum as (value, start, end).

    The value is END when a `)` or the end of the text comes first, and `end` is
    where that is.

    With `features`, `#+` and `#-` are applied. Without them a conditional is one
    datum together with what it guards.
    """
    while (token := token_at(text, position)) is not None and token.lastgroup != "close":
        kind, start, position = token.lastgroup, token.start(), token.end()
        if kind == "condition":
            test, _, position = required(text, position, None)
            value, _, position = required(text, position, features)
            if features is None or holds(test, features) == (token.group() == "#+"):
                return value, start, position
            continue
        if kind == "prefix":
            value, _, position = required(text, position, features)
            return value, start, position
        if kind == "open":
            items = []
            while (item := read_datum(text, position, features))[0] is not END:
                items.append(item[0])
                position = item[2]
            close = token_at(text, item[2])
            if close is None:
                raise ValueError(f"unbalanced form: {text[start:start + 80]!r}")
            return items, start, close.end()
        value = String(re.sub(r"\\(.)", r"\1", token.group()[1:-1], flags=re.S)) \
            if kind == "string" else token.group()
        return value, start, position
    end = len(text) if token is None else token.start()
    return END, end, end


def required(text, position, features):
    found = read_datum(text, position, features)
    if found[0] is END:
        raise ValueError(f"missing datum: {text[position:position + 80]!r}")
    return found


def read_all(text, features):
    position = 0
    while (found := read_datum(text, position, features))[0] is not END:
        yield found
        position = found[2]
    if (rest := token_at(text, found[2])) is not None:
        raise ValueError(f"unmatched `)`: {text[rest.start():rest.start() + 80]!r}")


def is_form_named(value, name):
    return isinstance(value, list) and bool(value) and isinstance(value[0], str) \
        and bare_name(value[0]) == name


def plist(items):
    return {bare_name(key): value for key, value in zip(items[::2], items[1::2])}


def defined_systems(registry, features):
    """Every `defsystem` under the registry: name -> (project, directory, options)."""
    systems = {}
    for tree in registry:
        for asd in sorted(tree.rglob("*.asd"), key=lambda path: (len(path.parts), str(path))):
            text = asd.read_text(encoding="utf-8", errors="replace")
            for value, _, _ in read_all(text, features):
                if is_form_named(value, "defsystem"):
                    systems.setdefault(bare_name(value[1]), (tree.name, asd.parent, plist(value[2:])))
    return systems


def dependency_name(dependency, features):
    if not isinstance(dependency, list):
        return bare_name(dependency).lower()
    kind = bare_name(dependency[0])
    if kind == "version":
        return dependency_name(dependency[1], features)
    if kind == "feature":
        return dependency_name(dependency[2], features) if holds(dependency[1], features) else None
    return f"{kind} {bare_name(dependency[1])}"


def component_files(directory, components, features):
    """The source files of sibling components, in the order ASDF would load them."""
    named = {bare_name(component[1]): component for component in components}
    visited = set()

    def visit(name):
        if name in visited:
            return
        visited.add(name)
        kind, _, *rest = named[name]
        options = plist(rest)
        if "if-feature" in options and not holds(options["if-feature"], features):
            return
        for dependency in options.get("depends-on", []):
            if (other := dependency_name(dependency, features)) in named:
                yield from visit(other)
        kind = bare_name(kind)
        if kind == "file":
            yield directory / f"{name}.lisp"
        elif kind == "module":
            inner = directory / str(options.get("pathname", name))
            yield from component_files(inner, options.get("components", []), features)

    for name in named:
        yield from visit(name)


def load_order(roots, systems, features):
    """(files as (project, path), unresolved system names) to load `roots`."""
    files, unresolved, visited = [], [], set()

    def visit(name):
        if name is None or name in visited:
            return
        visited.add(name)
        if name not in systems:
            unresolved.append(name)
            return
        project, directory, options = systems[name]
        for dependency in [*options.get("defsystem-depends-on", []), *options.get("depends-on", [])]:
            visit(dependency_name(dependency, features))
        directory = directory / str(options.get("pathname", ""))
        files.extend((project, path) for path in
                     component_files(directory, options.get("components", []), features))

    for root in roots:
        visit(root)
    return files, unresolved


class Source:
    """One source file cut into top-level forms, and what happened to each."""

    def __init__(self, project, path, tree):
        self.project, self.path = project, path
        self.name = path.relative_to(tree / project).as_posix()
        self.forms, self.failures, self.loaded, self.problem = [], {}, set(), ""
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
            packages = []
            for value, start, end in read_all(text, None):
                if not isinstance(value, list):
                    continue
                # Each chunk is loaded on its own, so it repeats the in-package forms before it.
                chunk = path.with_name(f"{path.stem}--form{len(self.forms)}.lisp")
                chunk.write_text("\n".join([*packages, text[start:end]]) + "\n", encoding="utf-8")
                self.forms.append((text.count("\n", 0, start) + 1, text[start:end], chunk))
                if is_form_named(value, "in-package"):
                    packages.append(text[start:end])
        except (OSError, ValueError) as error:
            self.problem = str(error).replace(str(tree), "")

    def fail(self, index, outcome, output, tree):
        line, form, _ = self.forms[index]
        self.failures.setdefault(index, {"line": line, "form": form[:200], "outcome": outcome,
                                         "output": output[-600:].replace(str(tree), "").strip()})

    def report(self):
        if self.problem or self.failures:
            status = "failed"
        else:
            status = "passed" if len(self.loaded) == len(self.forms) else "not-run"
        report = {"file": self.name, "status": status, "forms": len(self.forms),
                  "loaded": len(self.loaded),
                  "failures": [self.failures[index] for index in sorted(self.failures)]}
        return {**report, "problem": self.problem} if self.problem else report


def driver(steps):
    """Lisp that loads each step's chunk, marking its start and its end on stdout."""
    return "".join(
        f'(progn (format t "~&@@start {number}~%") (finish-output)\n'
        f"  (handler-case (load {lisp_string(source.forms[index][2])})\n"
        f'    (serious-condition (c) (format t "~&~A: ~A~&@@error {number}~%" (type-of c) c)))\n'
        f'  (format t "~&@@done {number}~%") (finish-output))\n'
        for number, (source, index) in enumerate(steps))


def watch(ncl, steps, timeout, deadline):
    """Run the steps in one NCL. Returns its output and why it was stopped, if it was."""
    with tempfile.TemporaryDirectory() as home:
        home = pathlib.Path(home)
        (home / "driver.lisp").write_text(driver(steps), encoding="utf-8")
        output, stopped = home / "output", ""
        with output.open("wb") as stream:
            process = subprocess.Popen(
                [str(ncl), "--eval", f"(load {lisp_string(home / 'driver.lisp')})"], cwd=home,
                env=environment(str(home), []), stdin=subprocess.DEVNULL, stdout=stream,
                stderr=subprocess.STDOUT)
            size, changed = 0, time.monotonic()
            while process.poll() is None and not stopped:
                time.sleep(0.05)
                now = time.monotonic()
                if output.stat().st_size != size:
                    size, changed = output.stat().st_size, now
                if now >= deadline:
                    stopped = "deadline"
                elif now - changed >= timeout:
                    stopped = "timeout"
            if stopped:
                process.kill()
            code = process.wait()
        return output.read_text(encoding="utf-8", errors="replace"), stopped or f"exit {code}"


MARKER = re.compile(r"^@@(start|error|done) (\d+)$\n?", re.M)


def load_project(ncl, sources, project, killed, tree, timeout, deadline):
    """Load the files of one project's closure, going on past every failing form.

    A form that ends the process is added to `killed` and left out of the restart,
    so there are at most as many restarts as forms. Returns why the project was
    abandoned, or "".
    """
    while True:
        steps = [(source, index) for source in sources for index in range(len(source.forms))
                 if (source.name, source.project, index) not in killed]
        if time.monotonic() >= deadline:
            return "deadline"
        output, ending = watch(ncl, steps, timeout, deadline)
        running, begun = None, 0
        for marker in MARKER.finditer(output):
            kind, number = marker[1], int(marker[2])
            source, index = steps[number]
            if kind == "start":
                running, begun = number, marker.end()
            elif kind == "error":
                source.fail(index, "error", output[begun:marker.start()], tree)
            else:
                running = None
                if index not in source.failures:
                    source.loaded.add(index)
        if running is None:
            finished = not steps or f"@@done {len(steps) - 1}" in output
            return "" if finished else f"{ending}: {output[-600:].replace(str(tree), '').strip()}"
        if ending == "deadline":
            return ending
        source, index = steps[running]
        outcome = "timeout" if ending == "timeout" else "crash"
        source.fail(index, outcome, f"{ending}\n{output[begun:]}", tree)
        killed.add((source.name, source.project, index))
        print(f"{project}: {outcome} in {source.project}/{source.name} "
              f"line {source.forms[index][0]}", file=sys.stderr)


def measure_files(ncl, cache, pins, names, timeout, budget):
    deadline = time.monotonic() + budget
    with tempfile.TemporaryDirectory() as tree:
        tree = pathlib.Path(tree)
        _, registry = unpack(cache, pins, tree)
        listed, output = evaluate(ncl, "(progn (print *features*))", [], timeout)
        features = {name.lower() for name in re.findall(r":([^\s()]+)", output)}
        if listed["status"] != "passed" or not features:
            raise ValueError(f"cannot read *features*: {listed['detail'] or output}")
        systems = defined_systems(registry, features)
        sources, killed, projects = {}, set(), {}
        orders = {name: load_order([name], systems, features) for name in names}
        # A project is measured after those it depends on, so a form that ends the
        # process is found once, by the project that owns it.
        for name in sorted(names, key=lambda name: len(orders[name][0])):
            files, unresolved = orders[name]
            for project, path in files:
                if path not in sources:
                    sources[path] = Source(project, path, tree)
            closure = [sources[path] for _, path in files]
            abandoned = load_project(ncl, closure, name, killed, tree, timeout, deadline)
            projects[name] = {"unresolved": unresolved, "abandoned": abandoned,
                              "own": [sources[path] for project, path in files if project == name]}
        for name, result in projects.items():
            result["files"] = [source.report() for source in result.pop("own")]
            failed = sum(file["status"] != "passed" for file in result["files"])
            print(f"{name}: {failed} of {len(result['files'])} files not passed", file=sys.stderr)
    return {"features": sorted(features), "projects": {name: projects[name] for name in names}}


def measure(ncl, cache, pins, names, timeout):
    with tempfile.TemporaryDirectory() as tree:
        asdf, registry = unpack(cache, pins, pathlib.Path(tree))
        return load_all(ncl, asdf, registry, pins["asdf"]["version"], names, timeout)


def load_all(ncl, asdf, registry, expected_version, names, timeout):
    # The whole --eval form is read before LOAD creates the ASDF package, so
    # ASDF symbols are looked up at run time instead of written as asdf:name.
    load = f"(load {lisp_string(asdf)})"
    version, output = evaluate(
        ncl, f'(progn {load} (funcall (find-symbol "ASDF-VERSION" "ASDF")))', registry, timeout)
    if version["status"] == "passed" and expected_version not in output:
        version = {"status": "failed", "detail": f"asdf-version printed {output[:200]!r}"}
    libraries = {}
    for name in names:
        form = f'(progn {load} (funcall (find-symbol "LOAD-SYSTEM" "ASDF") :{name}))'
        libraries[name], _ = evaluate(ncl, form, registry, timeout)
        print(f"{name}: {libraries[name]['status']} {libraries[name]['detail']}", file=sys.stderr)
    return {"asdf": version, "libraries": libraries}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("fetch", "run", "files"):
        commands.add_parser(command).add_argument("--cache", type=pathlib.Path, required=True)
    for command, names in (("run", "libraries"), ("files", "libraries and dependencies")):
        measured = commands.choices[command]
        measured.add_argument("--ncl", type=pathlib.Path, required=True)
        measured.add_argument("--commit", required=True)
        measured.add_argument("--run-id", required=True)
        measured.add_argument("--output", type=pathlib.Path, required=True)
        measured.add_argument("libraries", nargs="*", help=f"default: every pinned {names}")
    commands.choices["run"].add_argument(
        "--timeout", type=int, default=300, help="seconds per NCL process")
    commands.choices["files"].add_argument(
        "--timeout", type=int, default=120, help="seconds one form may take")
    commands.choices["files"].add_argument(
        "--budget", type=int, default=5400, help="seconds for the whole report")
    args = parser.parse_args(argv)
    pins = manifest()
    cache = args.cache.resolve()
    if args.command == "fetch":
        fetch(cache, pins)
        return 0
    measured = pins["libraries"] if args.command == "run" else archives(pins)
    unknown = sorted(set(args.libraries) - set(measured))
    if unknown:
        parser.error(f"unknown libraries: {unknown}")
    ncl, names = args.ncl.resolve(strict=True), args.libraries or list(measured)
    if args.command == "run":
        results = measure(ncl, cache, pins, names, args.timeout)
    else:
        results = measure_files(ncl, cache, pins, names, args.timeout, args.budget)
    args.output.write_text(
        json.dumps({"commit": args.commit, "run_id": args.run_id, **results}, indent=2) + "\n",
        encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
