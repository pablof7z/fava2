#!/usr/bin/env python3
"""Check transcript exports from a standalone terminal, a showcase and a script."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile

from terminal_pty import Terminal


def standalone(binary, directory):
    long_text = "long-output-" * 20
    card = r'PresentationWidget::new("Report\nLabel: ", {text: "visible", color: "cyan"})'
    with Terminal(binary, directory, ["-c", "/dev/null"]) as terminal:
        terminal.expect("fava> ")
        terminal.line(f'print!("{long_text}")', (long_text, "fava> "))
        terminal.line(card, ("Report", "Label: visible", "fava> "))
        terminal.line('print!("hidden input") // input=false', ("hidden input", "fava> "))
        terminal.line("assert!(false)", ("error: assertion failed", "fava> "))
        terminal.line("/dump", ("Wrote transcript to fava-repl-dump.txt", "fava> "))
        terminal.exit_normally()

    transcript = (directory / "fava-repl-dump.txt").read_text()
    assert transcript == (
        f'fava> print!("{long_text}")\n{long_text}\n'
        f"fava> {card}\nReport\nLabel: visible\n"
        "hidden input\n"
        "fava> assert!(false)\nerror: assertion failed: expected true, got false\n"
        "fava> /dump\n"
    ), repr(transcript)


def showcase(binary, directory, startup):
    with Terminal(binary, directory, ["-c", "/dev/null", startup]) as terminal:
        terminal.expect(("NIP-19 text has invalid Bech32 encoding or checksum", "fava> "))
        terminal.line("/help", ("Client commands:", "/profile", "Shared commands:", "/dump [file]", "fava> "))
        terminal.line('/dump "showcase transcript.txt"', "Wrote transcript to showcase transcript.txt")
        terminal.exit_normally()

    transcript = (directory / "showcase transcript.txt").read_text()
    assert '> $bad = decode("npub1notvalid")\n' in transcript, transcript
    assert 'NIP-19 text has invalid Bech32 encoding or checksum' in transcript
    assert transcript.endswith('fava> /dump "showcase transcript.txt"\n')


def modes_and_panes(binary, directory):
    startup = directory / "startup.fava"
    startup.write_text(
        '$p = pane!("Room", "child.fava")\n'
        '$p.run("/chat")\n'
        '$p.run("hello")\n'
        '$p.run("/dump mode.txt")\n'
        '$p.run("still here")\n'
        '$p.close()\n'
    )
    # A child's startup registers the client command before anyone uses its mode.
    (directory / "child.fava").write_text(
        'command!("chat", "chat.fava")\n'
        'PresentationWidget::new("Child startup\\nLabel: ", '
        '{text: "visible", color: "cyan"}) // output=true\n'
    )
    (directory / "chat.fava").write_text(
        'mode!({prompt: "room> ", on_line: "send.fava", args: [], '
        'view: PresentationWidget::new("live"), exit: "/stop"})\n'
    )
    (directory / "send.fava").write_text('print!("sent: ", $1) // output=true\n')
    with Terminal(binary, directory, ["-c", "/dev/null", str(startup)]) as terminal:
        terminal.expect(("sent: still here", "fava> "), timeout=25)
        terminal.line("/dump after-pane.txt", "Wrote transcript to after-pane.txt")
        terminal.exit_normally()

    in_mode = (directory / "mode.txt").read_text()
    assert "Child startup\nLabel: visible\n" in in_mode, in_mode
    assert "sent: hello\nroom> /dump mode.txt\n" in in_mode, in_mode
    assert "sent: /dump" not in in_mode
    after = (directory / "after-pane.txt").read_text()
    assert after.startswith(in_mode)
    assert "Wrote transcript to mode.txt\nsent: still here\n" in after, after


def batch(binary, directory):
    result = subprocess.run(
        [binary, "-c", "/dev/null"],
        input=(
            'print!("silent")\n'
            'print!("shown") // input=true output=true\n'
            '/dump batch.txt\n'
        ),
        text=True,
        capture_output=True,
        cwd=directory,
        timeout=10,
        check=True,
    )
    assert result.stderr == ""
    assert result.stdout == '> print!("shown")\nshown\n', result
    assert (directory / "batch.txt").read_text() == result.stdout


def main():
    binary, startup = map(os.path.abspath, sys.argv[1:])
    with tempfile.TemporaryDirectory(prefix="fava-repl-dump-") as scratch:
        directory = Path(scratch)
        standalone(binary, directory)
        showcase(binary, directory, startup)
        modes_and_panes(binary, directory)
        batch(binary, directory)


if __name__ == "__main__":
    main()
