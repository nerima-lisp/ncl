import os
import pty
import subprocess
import sys
import tempfile


def main():
    master, slave = pty.openpty()
    try:
        path = os.ttyname(slave)
        os.write(master, "Qé漢😀\n".encode("utf-8"))
        source = (
            f'(with-open-file (s "{path}" :direction :input) '
            r"(and (char= (peek-char nil s) #\Q) (listen s) "
            r"(char= (read-char s nil #\!) #\Q) "
            r"(progn (unread-char #\Q s) (char= (read-char s nil #\!) #\Q)) "
            r"(char= (peek-char nil s) #\é) "
            r"(char= (read-char s nil #\!) #\é) "
            r"(progn (unread-char #\é s) (char= (read-char s nil #\!) #\é)) "
            r"(char= (peek-char nil s) #\漢) "
            r"(char= (read-char s nil #\!) #\漢) "
            r"(progn (unread-char #\漢 s) (char= (read-char s nil #\!) #\漢)) "
            r"(char= (peek-char nil s) #\😀) "
            r"(char= (read-char s nil #\!) #\😀) "
            r"(progn (unread-char #\😀 s) (char= (read-char s nil #\!) #\😀))))"
        )
        result = subprocess.run(
            [sys.argv[1], "--eval", source], capture_output=True, text=True, timeout=10
        )
        assert result.returncode == 0, result.stderr
        assert result.stdout.strip() == "T", (result.stdout, result.stderr)
    finally:
        os.close(slave)
        os.close(master)

    source = (
        r"(and (char= (read-char) #\Q) "
        r"(char= (read-char) #\é) (char= (read-char) #\漢) "
        r"(char= (read-char) #\😀) (null (read-char nil nil nil)))"
    )
    result = subprocess.run(
        [sys.argv[1], "--eval", source],
        input="Qé漢😀",
        capture_output=True,
        text=True,
        timeout=10,
    )
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "T", (result.stdout, result.stderr)

    with tempfile.TemporaryDirectory() as directory:
        launcher = (
            "import os,sys; fd=os.open(sys.argv[1],os.O_RDONLY); "
            "os.dup2(fd,0); os.close(fd); os.execv(sys.argv[2],sys.argv[2:])"
        )
        source = r"(handler-case (progn (read-char) 0) (error () 1))"
        result = subprocess.run(
            [sys.executable, "-I", "-c", launcher, directory, sys.argv[1], "--eval", source],
            capture_output=True,
            text=True,
            timeout=10,
        )
        assert result.returncode == 0, result.stderr
        assert result.stdout.strip() == "1", (result.stdout, result.stderr)

        if sys.platform.startswith("linux"):
            fifo = os.path.join(directory, "input-output-fifo")
            os.mkfifo(fifo)
            source = (
                f'(with-open-file (s "{fifo}" :direction :io :if-exists :overwrite) '
                r"(and (handler-case (progn (read-char s) nil) (error () t)) "
                r"(handler-case (progn (read-byte s) nil) (error () t)) "
                r"(handler-case (progn (write-char #\a s) nil) (error () t)) "
                r"(handler-case (progn (write-byte 97 s) nil) (error () t)) "
                r"(= (file-position s) 0)))"
            )
            result = subprocess.run(
                [sys.argv[1], "--eval", source], capture_output=True, text=True, timeout=10
            )
            assert result.returncode == 0, result.stderr
            assert result.stdout.strip() == "T", (result.stdout, result.stderr)



    master, slave = pty.openpty()
    try:
        path = os.ttyname(slave)
        source = f'(with-open-file (s "{path}" :direction :input) (listen s))'
        result = subprocess.run(
            [sys.argv[1], "--eval", source], capture_output=True, text=True, timeout=10
        )
        assert result.returncode == 0, result.stderr
        assert result.stdout.strip() == "NIL", (result.stdout, result.stderr)
    finally:
        os.close(slave)
        os.close(master)

if __name__ == "__main__":
    main()
