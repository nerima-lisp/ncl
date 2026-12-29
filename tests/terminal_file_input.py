import os
import pty
import subprocess
import sys


def main():
    master, slave = pty.openpty()
    try:
        path = os.ttyname(slave)
        os.write(master, b"Q\n")
        source = (
            f'(with-open-file (s "{path}" :direction :input) '
            r"(and (char= (peek-char nil s) #\Q) "
            r"(char= (read-char s nil #\!) #\Q) "
            r"(progn (unread-char #\Q s) (char= (read-char s nil #\!) #\Q))))"
        )
        result = subprocess.run(
            [sys.argv[1], "--eval", source], capture_output=True, text=True, timeout=10
        )
        assert result.returncode == 0, result.stderr
        assert result.stdout.strip() == "T", (result.stdout, result.stderr)
    finally:
        os.close(slave)
        os.close(master)


if __name__ == "__main__":
    main()
