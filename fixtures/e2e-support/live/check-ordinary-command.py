#!/usr/bin/env python3
"""Prove standalone readiness, wire access, PID cleanup and absolute TTL ownership."""

import contextlib
import json
import os
from pathlib import Path
import select
import signal
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
Launcher = runpy.run_path(str(HERE / "run-supervised.py"))["Launcher"]


@contextlib.contextmanager
def process_exit(pid):
    """Observe actual process exit, without treating elapsed silence as cleanup proof."""
    if hasattr(os, "pidfd_open"):
        descriptor = os.pidfd_open(pid)
        try:
            yield lambda: bool(select.select([descriptor], [], [], 10)[0])
        finally:
            os.close(descriptor)
    else:
        with contextlib.closing(select.kqueue()) as queue:
            queue.control([select.kevent(pid, filter=select.KQ_FILTER_PROC,
                                         flags=select.KQ_EV_ADD,
                                         fflags=select.KQ_NOTE_EXIT)], 0)
            yield lambda: bool(queue.control(None, 1, 10))


def check(binary, ttl, explicit_cleanup):
    with tempfile.TemporaryDirectory(prefix="fava2-ordinary-command.") as temporary:
        started = subprocess.run(
            [sys.executable, str(HERE / "run-supervised.py"), "--start-ordinary",
             "--relay-bin", binary, "--ttl", str(ttl)],
            env={**os.environ, "TEST_TMPDIR": temporary},
            capture_output=True, text=True, timeout=15, check=True,
        )
        ready = json.loads(started.stdout)
        assert set(ready) == {"address", "pid"}, started.stdout
        assert ready["address"].startswith("ws://127.0.0.1:"), ready
        assert isinstance(ready["pid"], int), ready
        assert not started.stderr, started.stderr
        records = list(Path(temporary).glob("*.identity.json"))
        assert len(records) == 1, records
        record = json.loads(records[0].read_text())
        groups = [process["process_group"] for process in record["processes"].values()]
        try:
            with process_exit(ready["pid"]) as exited:
                subprocess.run(
                    ["bash", str(HERE / "check-local-relay.sh"), "--probe", ready["address"]],
                    timeout=10, check=True, capture_output=True, text=True,
                )
                if explicit_cleanup:
                    os.kill(ready["pid"], signal.SIGTERM)
                assert exited(), f"owner did not exit: {ready}"
            # The owner's exit follows its shared cleanup, including group-existence proof.
            assert not Path(record["work"]).exists(), record
            assert not records[0].exists(), records
            for group in groups:
                assert not Launcher.group_exists(group), group
            assert not list(Path(temporary).iterdir()), list(Path(temporary).iterdir())
        finally:
            with contextlib.suppress(ProcessLookupError):
                os.kill(ready["pid"], signal.SIGTERM)
    print(f"ordinary command: {'PID cleanup' if explicit_cleanup else 'absolute TTL'} passed")


if __name__ == "__main__":
    relay = str(Path(sys.argv[1]).resolve())
    check(relay, 180, True)
    check(relay, 5, False)
