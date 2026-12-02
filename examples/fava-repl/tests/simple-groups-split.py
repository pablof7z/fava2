#!/usr/bin/env python3
"""Drive the split-screen NIP-29 Alice & Bob showcase end-to-end in a real PTY."""

import argparse
import os
from pathlib import Path
import re
import tempfile
import time

from terminal_pty import Terminal

ROWS = 30
COLS = 120


class Screen:
    """Minimal VT100/ANSI screen tracker for verifying ratatui fullscreen diffs."""

    def __init__(self, rows=ROWS, cols=COLS):
        self.rows = rows
        self.cols = cols
        self.grid = [[" "] * cols for _ in range(rows)]
        self.r = 0
        self.c = 0
        self.pos = 0
        self.alt_entered = False
        self.alt_left = False

    def feed(self, data: bytes):
        if self.pos >= len(data):
            return
        chunk = data[self.pos :]
        if b"\x1b[?1049h" in chunk:
            self.alt_entered = True
        if b"\x1b[?1049l" in chunk:
            self.alt_left = True
        # Hold back any incomplete UTF-8 sequence at the tail of the chunk.
        valid_end = len(chunk)
        while valid_end > 0 and (chunk[valid_end - 1] & 0xC0) == 0x80:
            valid_end -= 1
        if valid_end > 0 and chunk[valid_end - 1] >= 0xC0:
            lead = chunk[valid_end - 1]
            expected = 2 if lead < 0xE0 else 3 if lead < 0xF0 else 4
            if len(chunk) - (valid_end - 1) < expected:
                valid_end -= 1
            else:
                valid_end = len(chunk)
        else:
            valid_end = len(chunk)
        text = chunk[:valid_end].decode("utf-8", errors="replace")
        i = 0
        n = len(text)
        consumed_chars = 0
        while i < n:
            ch = text[i]
            if ch == "\x1b":
                if i + 1 >= n:
                    break
                nxt = text[i + 1]
                if nxt == "[":
                    j = i + 2
                    while j < n and not ("@" <= text[j] <= "~"):
                        j += 1
                    if j >= n:
                        break
                    self._csi(text[i + 2 : j], text[j])
                    i = j + 1
                    consumed_chars = i
                    continue
                if nxt == "]":
                    j = i + 2
                    terminated = False
                    while j < n:
                        if text[j] == "\x07":
                            j += 1
                            terminated = True
                            break
                        if text[j] == "\x1b" and j + 1 < n and text[j + 1] == "\\":
                            j += 2
                            terminated = True
                            break
                        j += 1
                    if not terminated:
                        break
                    i = j
                    consumed_chars = i
                    continue
                i += 2
                consumed_chars = i
                continue
            if ch == "\r":
                self.c = 0
            elif ch == "\n":
                self.r = min(self.rows - 1, self.r + 1)
            elif ch == "\b":
                self.c = max(0, self.c - 1)
            elif ch >= " ":
                if 0 <= self.r < self.rows and 0 <= self.c < self.cols:
                    self.grid[self.r][self.c] = ch
                self.c = min(self.cols - 1, self.c + 1)
            i += 1
            consumed_chars = i
        self.pos += len(text[:consumed_chars].encode("utf-8"))

    def _csi(self, params: str, cmd: str):
        if params.startswith("?"):
            return
        parts = [int(p) if p.isdigit() else 0 for p in params.split(";")] if params else []
        if cmd in ("H", "f"):
            row = (parts[0] if len(parts) >= 1 and parts[0] else 1) - 1
            col = (parts[1] if len(parts) >= 2 and parts[1] else 1) - 1
            self.r = max(0, min(self.rows - 1, row))
            self.c = max(0, min(self.cols - 1, col))
        elif cmd == "A":
            self.r = max(0, self.r - (parts[0] if parts and parts[0] else 1))
        elif cmd == "B":
            self.r = min(self.rows - 1, self.r + (parts[0] if parts and parts[0] else 1))
        elif cmd == "C":
            self.c = min(self.cols - 1, self.c + (parts[0] if parts and parts[0] else 1))
        elif cmd == "D":
            self.c = max(0, self.c - (parts[0] if parts and parts[0] else 1))
        elif cmd == "G":
            col = (parts[0] if parts and parts[0] else 1) - 1
            self.c = max(0, min(self.cols - 1, col))
        elif cmd == "J":
            mode = parts[0] if parts else 0
            if mode == 2:
                self.grid = [[" "] * self.cols for _ in range(self.rows)]
            elif mode == 0:
                for c in range(self.c, self.cols):
                    self.grid[self.r][c] = " "
                for r in range(self.r + 1, self.rows):
                    self.grid[r] = [" "] * self.cols
        elif cmd == "K":
            mode = parts[0] if parts else 0
            if mode == 0:
                for c in range(self.c, self.cols):
                    self.grid[self.r][c] = " "
            elif mode == 2:
                self.grid[self.r] = [" "] * self.cols

    def text(self, *, col_start=0, col_end=None):
        end = self.cols if col_end is None else col_end
        return "\n".join("".join(row[col_start:end]) for row in self.grid)

    def pane_stream(self, col_start, col_end):
        """Inner text of a horizontal slice with wrapped lines joined for substring checks."""
        inner = []
        for row in self.grid:
            segment = "".join(row[col_start:col_end]).strip("│┃┌┐└┘┏┓┗┛─━")
            inner.append(segment.rstrip())
        return "".join(inner)


def wait_screen(term, screen, predicate, description, *, timeout=20.0, observe=None):
    deadline = time.monotonic() + timeout
    while True:
        screen.feed(term.output)
        if observe is not None:
            observe(screen)
        if predicate(screen):
            return
        remaining = deadline - time.monotonic()
        if remaining <= 0 or term.fd not in term.readers:
            break
        term.pump(min(remaining, 0.02))
    screen.feed(term.output)
    raise AssertionError(f"screen did not satisfy {description}:\n{screen.text()}")


def is_alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def wait_dead(pid, timeout=5.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not is_alive(pid):
            return True
        time.sleep(0.05)
    return not is_alive(pid)


def exercise(binary, showcase):
    left = (0, COLS // 2)
    right = (COLS // 2, COLS)

    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        with Terminal(binary, directory, [showcase]) as term:
            screen = Screen()

            # Step 1: alternate screen entered, Coordinator + Alice + Bob visible, focus hint shown.
            wait_screen(
                term,
                screen,
                lambda s: all(
                    needle in s.text()
                    for needle in (
                        "● Coordinator",
                        "Alice",
                        "Bob",
                        "^O / ⌥←→ switch pane",
                        "Step 1/6",
                        "Press enter to connect Alice and Bob>",
                    )
                ),
                "Step 1 initial split-screen layout",
            )
            assert screen.alt_entered, "split-screen did not enter alternate screen"

            # Step 1 -> 2: connect both and Alice creates fava-chat.
            # Observe that visual focus automatically shifts to Alice and Bob while their
            # commands animate, then automatically returns to Coordinator at Step 2's input!().
            seen = {"alice_focus": False, "bob_focus": False, "partial_connect": False}

            def watch_animation(s):
                left_txt = s.text(col_start=0, col_end=COLS // 2)
                right_txt = s.text(col_start=COLS // 2, col_end=COLS)
                if "● Alice" in left_txt:
                    seen["alice_focus"] = True
                if "● Bob" in right_txt:
                    seen["bob_focus"] = True
                if "/con" in left_txt and "/connect ws://" not in left_txt:
                    seen["partial_connect"] = True

            term.send("\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "● Coordinator" in s.text()
                    and "Step 2/6 · Connected & group created" in s.text()
                    and "Press enter for Bob to join fava-chat>" in s.text()
                    and "Created fava-chat" in s.pane_stream(*left)
                    and "Finding groups on" in s.pane_stream(*right)
                ),
                "Step 2 connected & group created with auto-focus back to Coordinator",
                observe=watch_animation,
            )
            assert seen["alice_focus"], "expected Alice panel to gain focus during $alice.run()"
            assert seen["bob_focus"], "expected Bob panel to gain focus during $bob.run()"
            assert seen["partial_connect"], (
                "expected to observe character-by-character typing of /connect in Alice's input"
            )
            assert b"38;5;147" in term.output, (
                "expected color-coded slash command ANSI sequence (38;5;147) in PTY output; "
                f"saw 256-color codes: {sorted(set(re.findall(rb'38;5;\\d+', term.output)))}"
            )

            # Step 2 -> 3: Bob joins fava-chat.
            term.send("\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "Step 3/6 · Bob joins the group" in s.text()
                    and "Press enter to open live chat in both panes>" in s.text()
                    and "Joined fava-chat" in s.pane_stream(*right)
                ),
                "Step 3 Bob joined",
            )

            # Step 3 -> 4: both open /chat and Alice sends the first message -> visible in BOTH panes
            # with Alice's kind:0 profile name rather than a raw pubkey.
            term.send("\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "Step 4/6 · Live NIP-29 group chat" in s.text()
                    and "Press enter for Bob to reply>" in s.text()
                    and "Alice: Hey Bob! Welcome to fava-chat." in s.pane_stream(*left)
                    and "Alice: Hey Bob! Welcome to fava-chat." in s.pane_stream(*right)
                ),
                "Step 4 Alice's message visible with kind:0 author name in both Alice and Bob panes",
            )

            # Step 4 -> 5: Bob replies -> visible in BOTH panes with Bob's kind:0 profile name.
            term.send("\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "● Coordinator" in s.text()
                    and "Step 5/6 · Your turn — chat live!" in s.text()
                    and "Chat in Alice/Bob (^O), or press enter to wrap up>" in s.text()
                    and "Bob: Hi Alice! Seeing your message live in my pane." in s.pane_stream(*left)
                    and "Bob: Hi Alice! Seeing your message live in my pane." in s.pane_stream(*right)
                ),
                "Step 5 Bob's reply visible with kind:0 author name in both panes",
            )

            # Switch focus to Alice with Ctrl+O and send a live chat message; verify Bob receives it.
            term.send("\x0f")
            wait_screen(
                term,
                screen,
                lambda s: "● Alice" in s.text(col_start=0, col_end=COLS // 2),
                "focus moved to Alice via Ctrl+O",
                timeout=10,
            )
            term.send("Live from Alice pane!\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "Alice: Live from Alice pane!" in s.pane_stream(*left)
                    and "Alice: Live from Alice pane!" in s.pane_stream(*right)
                ),
                "Alice's live message delivered to Bob's pane with kind:0 author name",
            )

            # Switch focus to Bob with Ctrl+O and send a live reply; verify Alice receives it.
            term.send("\x0f")
            wait_screen(
                term,
                screen,
                lambda s: "● Bob" in s.text(col_start=COLS // 2, col_end=COLS),
                "focus moved to Bob via Ctrl+O",
                timeout=10,
            )
            term.send("Live from Bob pane!\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "Bob: Live from Bob pane!" in s.pane_stream(*left)
                    and "Bob: Live from Bob pane!" in s.pane_stream(*right)
                ),
                "Bob's live reply delivered to Alice's pane with kind:0 author name",
            )

            # Cycle focus back to Coordinator with Ctrl+O and advance to Step 6.
            term.send("\x0f")
            wait_screen(
                term,
                screen,
                lambda s: "● Coordinator" in s.text(),
                "focus returned to Coordinator via Ctrl+O",
                timeout=10,
            )
            # Step 6 -> verify focus auto-returned to Coordinator after Bob's `/chat stop`.
            term.send("\r")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "● Coordinator" in s.text()
                    and "Step 6/6 · Walkthrough complete" in s.text()
                    and "Alice: 5" in s.text()
                    and "Bob: 5" in s.text()
                    and "fava>" in s.text()
                ),
                "Step 6 walkthrough complete with 5 messages on both sides",
            )

            # Capture the disposable relay supervisor PID and confirm it is alive.
            term.send('print!("RELAY_PID=${ordinary.pid}")\r')
            wait_screen(
                term,
                screen,
                lambda s: bool(re.search(r"RELAY_PID=\d+", s.text())),
                "RELAY_PID printed in coordinator",
                timeout=10,
            )
            match = re.search(r"RELAY_PID=(\d+)", screen.text())
            relay_pid = int(match.group(1))
            assert is_alive(relay_pid), f"expected disposable relay supervisor {relay_pid} to be alive"

            # Ctrl-D in Alice closes ONLY Alice (Bob and Coordinator stay alive in split-screen).
            term.send("\x0f")
            wait_screen(
                term,
                screen,
                lambda s: "● Alice" in s.text(col_start=0, col_end=COLS // 2),
                "focus moved to Alice before child Ctrl-D",
                timeout=10,
            )
            term.send("\x04")
            wait_screen(
                term,
                screen,
                lambda s: (
                    "● Coordinator" in s.text()
                    and "Bob" in s.text()
                    and "● Alice" not in s.text()
                    and "┌ Alice " not in s.text()
                ),
                "Alice closed alone while Bob and Coordinator remain open",
                timeout=10,
            )
            assert is_alive(relay_pid), "disposable relay should still be alive after closing one child pane"

            # Ctrl-D in Bob closes the last child pane and cleanly leaves alternate screen back to Coordinator.
            term.send("\x0f")
            wait_screen(
                term,
                screen,
                lambda s: "● Bob" in s.text(),
                "focus moved to Bob before closing last child pane",
                timeout=10,
            )
            term.send("\x04")
            wait_screen(
                term,
                screen,
                lambda s: s.alt_left,
                "closing last child pane leaves alternate screen cleanly",
                timeout=10,
            )
            assert is_alive(relay_pid), "coordinator and relay should stay alive after closing last child pane"

            # Now Ctrl-D at the Coordinator prompt exits everything and stops the relay.
            term.exit_normally()
            screen.feed(term.output)
            assert screen.alt_left, "split-screen did not leave alternate screen on exit"
            assert wait_dead(relay_pid), f"disposable relay supervisor {relay_pid} stayed alive after exit"

        # Verify Ctrl-C mid-animation interrupts cleanly, leaves alternate screen, and exits 130.
        with Terminal(binary, directory, [showcase]) as term:
            screen = Screen()
            wait_screen(
                term,
                screen,
                lambda s: "Press enter to connect Alice and Bob>" in s.text(),
                "Step 1 prompt before Ctrl-C check",
            )
            term.send("\r")
            wait_screen(
                term,
                screen,
                lambda s: "● Alice" in s.text(col_start=0, col_end=COLS // 2),
                "Alice gained focus for animation before Ctrl-C",
                timeout=10,
            )
            term.send("\x03")
            deadline = time.monotonic() + 10.0
            status = None
            while time.monotonic() < deadline:
                pid, st = os.waitpid(term.pid, os.WNOHANG)
                if pid:
                    term.readers.pop(term.fd, None)
                    os.close(term.fd)
                    term.pid = None
                    status = os.waitstatus_to_exitcode(st)
                    break
                term.pump(0.02)
            assert status == 130, f"expected Ctrl-C exit status 130, got {status}"
            screen.feed(term.output)
            assert screen.alt_left, "Ctrl-C mid-animation did not leave alternate screen"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    args = parser.parse_args()
    exercise(args.binary, args.showcase)


if __name__ == "__main__":
    main()
