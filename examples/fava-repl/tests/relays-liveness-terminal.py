#!/usr/bin/env python3
"""Exercise the relays-liveness showcase, live PoolCard transitions, and on_exit PID cleanup in a real PTY."""

import argparse
import os
from pathlib import Path
import tempfile
import time

from terminal_pty import Terminal

ALICE_SECRET = f"{1:064x}"
ALICE_PROMPT = "79be667ef9dc…> "


def wait_pid_gone(pid: int, timeout: float = 5.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        except PermissionError:
            return
        time.sleep(0.05)
    raise AssertionError(f"relay process {pid} was still alive after REPL exit")


def wait_path_gone(path: Path, timeout: float = 5.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not path.exists():
            return
        time.sleep(0.05)
    raise AssertionError(f"state file {path} still existed after relay exit")


def exercise_showcase_in_pty(binary: str, showcase: str) -> None:
    """Run the full relays-liveness showcase inside a real terminal PTY."""
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        meta_file = directory / "relays.tsv"
        init = directory / "liveness-init.fava"
        init.write_text(
            f'$alice_signer = LocalSigner::try_from("{ALICE_SECRET}")\n'
            f'$meta_file = "{meta_file}"\n'
        )

        with Terminal(binary, directory, ["-c", str(init), showcase]) as terminal:
            # A PoolCard redraw is a terminal diff, not a linear transcript: it can be emitted
            # between any two narrative lines. Wait for each fact independently so the test
            # observes the whole walkthrough without mistaking redraw ordering for behavior.
            for text in (
                "WebSocket Liveness Recovery Showcase",
                "1. Responsive idle relay (Ping -> Pong) & TrafficLog exclusion",
                "Relay pool",
                "1 OF 1 CONNECTED",
                "2. Silent WebSocket recovery & missed-event catch-up (~10 s)",
                "10 s Pong timeout dropped silent socket #1",
                "3. Wake cancels Retrying backoff while Disconnected stays idle",
                "retrying",
                "offline",
                "Retrying relay reconnected immediately",
                "4. Bounded 20 s dial timeout (CONNECT_DEADLINE)",
                "connecting",
                "WebSocket connect timed out",
                "WebSocket liveness recovery showcase passed.",
                ALICE_PROMPT,
            ):
                terminal.expect(text, timeout=90)

            # Confirm the live PoolCard is expanded at the final prompt showing 1 connected and 4 disconnected relays.
            offset = terminal.send('print!("FINAL_", "CHECK")\r')
            terminal.expect(
                ("FINAL_CHECK", "1 OF 5 CONNECTED", "Relay pool", "4 disconnected", ALICE_PROMPT),
                offset,
            )

            # Capture all 5 spawned relay PIDs and state files to a scratch file (immune to 120-col
            # PTY line wrapping on deep temp paths) so we can verify clean on_exit teardown.
            offset = terminal.send(
                'cmd!("printf \'%s|%s\\n\' '
                '\'${resp.pid}\' \'${resp.state_file}\' '
                '\'${silent.pid}\' \'${silent.state_file}\' '
                '\'${wake.pid}\' \'${wake.state_file}\' '
                '\'${idle.pid}\' \'${idle.state_file}\' '
                '\'${hang.pid}\' \'${hang.state_file}\' '
                '> \'${meta_file}\' && printf \'%s_%s\' META SAVED")\r'
            )
            terminal.expect(("META_SAVED", ALICE_PROMPT), offset)

            lines = [line for line in meta_file.read_text().splitlines() if line]
            assert len(lines) == 5, lines
            pids = []
            state_files = []
            for line in lines:
                pid_text, state_path = line.split("|", 1)
                pid = int(pid_text)
                os.kill(pid, 0)
                pids.append(pid)
                path = Path(state_path)
                assert path.exists(), f"expected state file {path} to exist before REPL exit"
                state_files.append(path)

            terminal.exit_normally()

        for pid in pids:
            wait_pid_gone(pid)
        for state_file in state_files:
            wait_path_gone(state_file)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    args = parser.parse_args()
    exercise_showcase_in_pty(args.binary, args.showcase)


if __name__ == "__main__":
    main()
