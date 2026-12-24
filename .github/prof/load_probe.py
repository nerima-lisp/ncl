"""Load the whole suite in four processes at once, before and after, on one host."""
import concurrent.futures as cf, re, subprocess, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, "scripts")
import ansi_test_inclusion as inc

source, binaries = Path(sys.argv[1]), sorted(Path(sys.argv[2]).iterdir(), reverse=True)
DRIVER = f"""(defvar *root-path*
  (make-pathname :name nil :type nil :version nil :defaults (truename "init.lsp")))
{inc._policy_declaim("safety-3")}
(let ((*default-pathname-defaults* *root-path*)) (load "gclload1.lsp"))
(let ((*default-pathname-defaults* *root-path*)) (load "gclload2.lsp"))
(write-string "@@ENTRIES ")
(princ (length (cdr regression-test::*entries*)))
(terpri)
(finish-output)
"""
model = next(line.split(":")[1].strip() for line in Path("/proc/cpuinfo").read_text().split("\n")
             if line.startswith("model name"))


def run(binary, tree):
    start = time.monotonic()
    done = subprocess.run([binary, "--load", "driver.lsp"], cwd=tree, capture_output=True, timeout=600)
    return time.monotonic() - start, done


for round_ in (1, 2):
    for binary in binaries:
        with tempfile.TemporaryDirectory() as directory:
            trees = [Path(directory) / str(worker) for worker in range(4)]
            for tree in trees:
                inc._copy_suite_tree(source, tree)
                (tree / "driver.lsp").write_text(DRIVER)
            for label in ("cold", "warm"):
                with cf.ThreadPoolExecutor(4) as pool:
                    results = list(pool.map(run, [binary] * 4, trees))
                entries = {re.search(rb"@@ENTRIES (\d+)", done.stdout)[1].decode()
                           for _, done in results if done.returncode == 0}
                print(f"RESULT {model} | round={round_} {binary.name} {label} "
                      f"seconds={' '.join(f'{seconds:.1f}' for seconds, _ in results)} "
                      f"exits={[done.returncode for _, done in results]} entries={sorted(entries)}",
                      flush=True)
