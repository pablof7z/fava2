"""Drive a normal fava-repl launcher through its inline terminal UI."""

import contextlib
import errno
import fcntl
import os
import pty
import re
import select
import signal
import struct
import termios
import time


CONTROL = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]")
WHITESPACE = re.compile(rb"\s+")


class Terminal:
    readers = {}

    def __init__(self, binary, directory, args, *, state_dir=None):
        self.output = bytearray()
        self.cursor_query_end = 0
        state_dir = directory / "state" if state_dir is None else state_dir
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.chdir(directory)
            os.execve(
                binary,
                [binary, *args],
                dict(
                    os.environ,
                    TERM="xterm-256color",
                    XDG_CONFIG_HOME=str(directory),
                    XDG_STATE_HOME=str(state_dir),
                ),
            )
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 120, 0, 0))
        self.readers[self.fd] = self

    def send(self, keys):
        offset = len(self.output)
        os.write(self.fd, keys.encode())
        return offset

    def rendered(self, offset):
        # The inline terminal draws a diff, moving the cursor past already-blank cells.
        return WHITESPACE.sub(b"", CONTROL.sub(b"", self.output[offset:]))

    def expect(self, text, offset=0, *, timeout=12):
        parts = (text,) if isinstance(text, str) else text
        expected = re.compile(
            b".*?".join(re.escape(WHITESPACE.sub(b"", part.encode())) for part in parts)
        )
        deadline = time.monotonic() + timeout
        while not expected.search(self.rendered(offset)):
            remaining = deadline - time.monotonic()
            if remaining <= 0 or self.fd not in self.readers:
                break
            self.pump(remaining)
        else:
            return
        screen = CONTROL.sub(b"", self.output).decode(errors="replace")
        raise AssertionError(f"terminal did not show {text!r}:\n{screen[-6000:]}")

    @classmethod
    def pump(cls, timeout):
        # Either terminal can need a cursor-position response while we watch the other.
        for fd in select.select(list(cls.readers), [], [], timeout)[0]:
            terminal = cls.readers[fd]
            try:
                chunk = os.read(fd, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                chunk = b""
            if not chunk:
                cls.readers.pop(fd, None)
                continue
            terminal.output.extend(chunk)
            while True:
                query = terminal.output.find(b"\x1b[6n", terminal.cursor_query_end)
                if query < 0:
                    break
                terminal.cursor_query_end = query + len(b"\x1b[6n")
                os.write(fd, b"\x1b[1;1R")

    def line(self, line, expected):
        self.expect(expected, self.send(line + "\r"))

    def command(self, line, *expected):
        offset = self.send(line + "\r")
        self.expect(expected, offset)
        output = self.rendered(offset)
        json_starts = (b'{"', b'["', b"[{", b"[]", b"{}")
        assert not any(start in output for start in json_starts), (line, output)

    def close(self):
        # Closing the master first lets the OS finish tearing down the controlling terminal.
        self.readers.pop(self.fd, None)
        os.close(self.fd)
        with contextlib.suppress(ProcessLookupError):
            os.kill(self.pid, signal.SIGKILL)
        os.waitpid(self.pid, 0)

    def exit_normally(self):
        self.send("\x04")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            pid, status = os.waitpid(self.pid, os.WNOHANG)
            if pid:
                self.readers.pop(self.fd, None)
                os.close(self.fd)
                self.pid = None
                assert os.waitstatus_to_exitcode(status) == 0
                return
            self.pump(0.02)
        raise AssertionError("terminal did not exit on Ctrl-D")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.pid is not None:
            self.close()
