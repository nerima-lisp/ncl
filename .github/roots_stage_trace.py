import importlib.util
import io
import json
import locale
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading
import time


spec = importlib.util.spec_from_file_location("cl_bench_supervisor", sys.argv[1])
supervisor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(supervisor)
output = Path(os.environ["CLOS_STAGE_TRACE"])
lock = threading.Lock()


def record(event):
    with lock, output.open("a", encoding="utf-8") as stream:
        stream.write(json.dumps(event) + "\n")


def run_child(command, cwd, timeout=supervisor.CHILD_TIMEOUT_SECONDS):
    environment = os.environ.copy()
    environment.pop(supervisor.CHECKPOINT_ENV, None)
    started = time.monotonic()
    try:
        process = subprocess.Popen(command, cwd=cwd, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, env=environment,
                                   start_new_session=os.name == "posix")
    except (OSError, ValueError) as error:
        return subprocess.CompletedProcess(command, 127, "", str(error))
    deadline = time.monotonic() + timeout
    try:
        record({"pid": process.pid, "event": "start", "elapsed": 0, "monotonic": started})
    except OSError:
        if os.name == "posix":
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        else:
            process.kill()
        process.communicate()
        raise
    stdout, stderr, errors = [], [], []

    def consume(pipe, lines, markers=False):
        try:
            for line in pipe:
                lines.append(line)
                if markers and line.startswith(b"CL-BENCH-STAGE "):
                    try:
                        marker = line.decode(locale.getpreferredencoding(False)).strip()
                        record({"pid": process.pid, "event": "stage", "marker": marker,
                                "elapsed": time.monotonic() - started})
                    except OSError as error:
                        errors.append(error)
                    except UnicodeError:
                        pass
        except OSError as error:
            errors.append(error)
        finally:
            pipe.close()

    readers = [threading.Thread(target=consume, args=(process.stdout, stdout)),
               threading.Thread(target=consume, args=(process.stderr, stderr, True))]
    for reader in readers:
        reader.start()
    timed_out = False
    try:
        process.wait(timeout=max(0, deadline - time.monotonic()))
        for reader in readers:
            reader.join(timeout=max(0, deadline - time.monotonic()))
        if any(reader.is_alive() for reader in readers):
            raise subprocess.TimeoutExpired(command, timeout)
    except subprocess.TimeoutExpired:
        timed_out = True
        if os.name == "posix":
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        else:
            process.kill()
        process.wait()
    for reader in readers:
        reader.join()
    if errors:
        raise errors[0]
    record({"pid": process.pid, "event": "timeout" if timed_out else "exit",
            "elapsed": time.monotonic() - started, "returncode": process.returncode})
    def decode(lines):
        with io.TextIOWrapper(io.BytesIO(b"".join(lines))) as stream:
            return stream.read()

    return subprocess.CompletedProcess(command, None if timed_out else process.returncode,
                                       decode(stdout), decode(stderr))


supervisor._run_child = run_child
raise SystemExit(supervisor.main(sys.argv[2:]))
