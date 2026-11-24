#!/usr/bin/env python3
"""Drive two actual fava-repl terminals against an ordinary or an enforcing test relay."""

import argparse
import contextlib
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time


GROUP = "terminal-chat"
OWNER = f"{1:064x}"
PEER = f"{2:064x}"
INVITEE = f"{3:064x}"
OWNER_KEY = "79be667ef9dc…"
PEER_KEY = "c6047f9441ed…"
CONTROL = re.compile(rb"\x1b\[[0-?]*[ -/]*[@-~]")
WHITESPACE = re.compile(rb"\s+")


class Terminal:
    readers = {}

    def __init__(self, binary, showcase, directory, secret, label):
        init = directory / f"{label}.fava"
        init.write_text(f'$chat_signer = LocalSigner::try_from("{secret}")\n')
        self.output = bytearray()
        self.cursor_query_end = 0
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.chdir(directory)
            os.execve(
                binary,
                [binary, "-c", str(init), showcase],
                dict(os.environ, TERM="xterm-256color", XDG_CONFIG_HOME=str(directory)),
            )
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 120, 0, 0))
        self.readers[self.fd] = self

    def send(self, keys):
        offset = len(self.output)
        os.write(self.fd, keys.encode())
        return offset

    def expect(self, text, offset=0):
        # The inline terminal draws a diff, moving the cursor past already-blank cells.
        expected = WHITESPACE.sub(b"", text.encode())
        deadline = time.monotonic() + 12
        while expected not in WHITESPACE.sub(b"", CONTROL.sub(b"", self.output[offset:])):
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
                cls.readers.pop(fd)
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


def batch(binary, directory, relay, commands):
    run = subprocess.run(
        [binary, "-c", "/dev/null", "--var", f"relay={relay}", "--var", f"group_id={GROUP}"],
        input='run!("plain")\n' + commands,
        text=True,
        capture_output=True,
        cwd=directory,
        env=dict(os.environ, XDG_CONFIG_HOME=str(directory)),
        timeout=35,
    )
    assert run.returncode == 0, run.stdout + run.stderr


def exercise(binary, showcase, relay, enforcing):
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        with contextlib.ExitStack() as terminals:
            owner = terminals.enter_context(Terminal(binary, showcase, directory, OWNER, "owner"))
            peer = terminals.enter_context(Terminal(binary, showcase, directory, PEER, "peer"))
            owner.expect(f"{OWNER_KEY}> ")
            peer.expect(f"{PEER_KEY}> ")
            owner.line("/help", "Client commands:")
            owner.line(f"/connect {relay}", "Using ")
            peer.line(f"/connect {relay}", "Using ")
            owner.line(f"/create {GROUP}", f"Created {GROUP}")
            if enforcing:
                batch(
                    binary, directory, relay,
                    f'$fava.log_in(LocalSigner::try_from("{OWNER}"))\n'
                    '$closed = SimpleGroup::new("closed-room", [$relay])\n'
                    '$sent = $closed.publish($fava, $closed.create_group()).start()\n'
                    'wait!($fava.publication($sent).record.accepted_relays().count == 1)\n'
                    '$edit = $closed.edit_metadata(null).name("Closed Room").closed(true)\n'
                    '$sent = $closed.publish($fava, $edit).start()\n'
                    'wait!($fava.publication($sent).record.accepted_relays().count == 1)\n',
                )
            else:
                # An ordinary relay stores the request. Seed the metadata an enforcing relay
                # derives from it, then use the same UI and wire checks on both relays.
                batch(
                    binary, directory, relay,
                    f'$fava.log_in(LocalSigner::try_from("{OWNER}"))\n'
                    '$metadata = EventBuilder::new().kind(39000).tag(["d", $group_id])\n'
                    '$sent = $fava.publish($metadata).only_on_relays([$relay]).start()\n'
                    'wait!($fava.publication($sent).record.is_terminal() == true)\n'
                    'assert_eq!($fava.publication($sent).record.accepted_relays().count, 1)\n'
                    '$closed = EventBuilder::new().kind(39000).tag(["d", "closed-room"]).tag(["name", "Closed Room"]).tag(["closed"])\n'
                    '$sent = $fava.publish($closed).only_on_relays([$relay]).start()\n'
                    'wait!($fava.publication($sent).record.is_terminal() == true)\n'
                    'assert_eq!($fava.publication($sent).record.accepted_relays().count, 1)\n',
                )
            owner.line(
                'wait!($hosted.live.count == 2)\r'
                'print!("Discovered groups: ${hosted.live.count}")',
                "Discovered groups: 2",
            )
            listed = owner.send("/list-groups\r")
            owner.expect(f"{GROUP}  Open", listed)
            if not enforcing:
                owner.expect("Closed Room  closed-room  Closed", listed)
            assert b'"metadata"' not in owner.output[listed:]
            peer.line(f"/join {GROUP}", f"Joined {GROUP}")
            if enforcing:
                peer.line("/join closed-room", "group is closed, you need an invite code")
                peer.line(
                    '$current_group = $group.id()\rprint!("Selected group is ${current_group}")',
                    f"Selected group is {GROUP}",
                )
            owner.send(f'$alice = LocalSigner::try_from("{INVITEE}").public_key()\r')
            owner.line("/invite $alice", "Added member ")

            # Both sides observe the group over independent sessions.
            owner.line("/chat", f"{GROUP}> ")
            peer.line("/chat", f"{GROUP}> ")
            draft = owner.send("draft#$alice\x1b[D\x1b[D")
            owner.expect("draft#$alice", draft)
            peer.send("first incoming message\rsecond incoming message\r")
            owner.expect("first incoming message", draft)
            owner.expect("second incoming message", draft)
            sent = "draft#$ali!ce"
            owner.send("!\r")
            peer.expect(sent)

            owner.line("/chat stop", f"{OWNER_KEY}> ")
            owner.line(
                '$reads = $fava.pool().relay($relay).subscriptions().count\r'
                'print!("Reads after chat: ${reads}")',
                "Reads after chat: 1",
            )
            peer.line("/chat stop", f"{PEER_KEY}> ")
            owner.line(
                '$current_group = $group.id()\rprint!("Selected group is ${current_group}")',
                f"Selected group is {GROUP}",
            )
            owner.exit_normally()
            peer.exit_normally()

        # A third connection independently reads the exact message and membership evidence.
        if enforcing:
            membership = (
                '$members = $group.members($fava).0.query.start()\n'
                'wait!($members.live.count == 3)\n'
            )
        else:
            membership = (
                '$manage = $group.content_subscribe($fava, { kinds: [9007, 9021, 9000] }).start()\n'
                'wait!($manage.heard.eose.count == 1)\n'
                'assert_eq!($manage.event_count, 3)\n'
                '$invite = $group.content_subscribe($fava, { kinds: 9000 }).start()\n'
                'wait!($invite.heard.eose.count == 1)\n'
                f'$invitee = LocalSigner::try_from("{INVITEE}").public_key()\n'
                'assert_eq!($invite.events.0.tags.1, ["p", $invitee])\n'
            )
        batch(
            binary, directory, relay,
            '$group = SimpleGroup::new($group_id, [$relay])\n'
            '$read = $group.content_subscribe($fava, { kinds: 9 }).start()\n'
            'wait!($read.heard.eose.count == 1)\n'
            'assert_eq!($read.event_count, 3)\n'
            f'$own = $group.content_subscribe($fava, {{ kinds: 9, authors: '
            f'LocalSigner::try_from("{OWNER}").public_key() }}).start()\n'
            'wait!($own.heard.eose.count == 1)\n'
            'assert_eq!($own.event_count, 1)\n'
            f'assert_eq!($own.events.0.content, {json.dumps(sent)})\n'
            + membership,
        )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    parser.add_argument("--relay")
    parser.add_argument("--ordinary-relay", type=os.path.abspath)
    parser.add_argument("--supervisor", type=os.path.abspath)
    parser.add_argument("--enforcing", action="store_true")
    args = parser.parse_args()
    if args.relay:
        exercise(args.binary, args.showcase, args.relay, args.enforcing)
        return
    if args.ordinary_relay and args.supervisor:
        subprocess.run(
            [sys.executable, args.supervisor, "--profile", "ordinary", "--relay-bin",
             args.ordinary_relay, "--", sys.executable, os.path.abspath(__file__),
             args.binary, args.showcase, "--relay", "{relay}"],
            check=True,
        )
        return
    parser.error("provide a relay address or the ordinary fixture executable and supervisor")


if __name__ == "__main__":
    main()
