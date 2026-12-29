import os
import pty
import subprocess
import sys


def main():
    master, slave = pty.openpty()
    try:
        result = subprocess.run(
            [sys.argv[1], "--eval", "(null (read-char-no-hang))"],
            stdin=slave,
            capture_output=True,
            text=True,
            timeout=10,
        )
        assert result.returncode == 0, result.stderr
        assert result.stdout.strip() == "T", (result.stdout, result.stderr)
    finally:
        os.close(slave)
        os.close(master)


if __name__ == "__main__":
    main()
