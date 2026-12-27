import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path("specs/tla")
BOUNDS = ((3, 1, 1), (2, 2, 1), (2, 1, 2), (2, 3, 2), (3, 3, 1))
PROPERTIES = ("EpochMonotonic", "NativeStays", "EventuallyReleased")


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"expected exactly one occurrence of {old!r}")
    return text.replace(old, new)


def main():
    template = (ROOT / "stw.cfg").read_text()
    with tempfile.TemporaryDirectory(prefix="ncl-stw-diagnostic-") as temp:
        directory = Path(temp)
        shutil.copyfile(ROOT / "stw.tla", directory / "stw.tla")
        for threads, epoch, roots in BOUNDS:
            config = replace_once(template, "Threads = {t1, t2}",
                                  f"Threads = {{{', '.join(f't{i}' for i in range(1, threads + 1))}}}")
            config = replace_once(config, "MaxEpoch = 1", f"MaxEpoch = {epoch}")
            config = replace_once(config, "RootVersions = {r1}",
                                  f"RootVersions = {{{', '.join(f'r{i}' for i in range(1, roots + 1))}}}")
            for prop in PROPERTIES:
                case = replace_once(config, "PROPERTIES EpochMonotonic NativeStays EventuallyReleased",
                                    f"PROPERTY {prop}")
                (directory / "stw.cfg").write_text(case)
                print(f"STW bounds=({threads},{epoch},{roots}) property={prop}", flush=True)
                result = subprocess.run(["tlc", "-workers", "1", "-config", "stw.cfg", "stw.tla"],
                                        cwd=directory, check=False)
                if result.returncode != 0:
                    return result.returncode
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
