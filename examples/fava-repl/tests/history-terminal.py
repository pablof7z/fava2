#!/usr/bin/env python3
"""Exercise persistent recall and regex selection through the fava-repl terminal."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile

from terminal_pty import Terminal


PROMPT = "fava> "
SEARCH = "History regex:"
UP = "\x1b[A"
DOWN = "\x1b[B"
LEFT = "\x1b[D"
ESC = "\x1b"


def start_session(binary, directory, state_dir):
    directory.mkdir()
    return Terminal(binary, directory, ["-c", "/dev/null"], state_dir=state_dir)


def search(terminal, pattern):
    terminal.expect(SEARCH, terminal.send("\x12"))
    return terminal.send(pattern)


def record(binary, directory, state_dir):
    with start_session(binary, directory, state_dir) as terminal:
        terminal.expect(PROMPT)
        terminal.line('print!("hidden-", "ran") // input=false', ("hidden-ran", PROMPT))
        terminal.line('$answer = input!("Test question") // output=false', "Test question>")
        terminal.line("answer-is-private-fixture", PROMPT)
        terminal.line('print!(\r"persist-",\r"multi")', ("persist-multi", PROMPT))
        terminal.line('print!("journal-red", "-ran")', ("journal-red-ran", PROMPT))
        terminal.line('print!("journal-blue", "-ran")', ("journal-blue-ran", PROMPT))
        terminal.exit_normally()

    # Piped input must not add to the same interactive history file.
    batch = subprocess.run(
        [binary, "-c", "/dev/null"],
        input='print!("piped-", "fixture") // output=true\n',
        text=True,
        capture_output=True,
        cwd=directory,
        env=dict(os.environ, XDG_CONFIG_HOME=str(directory), XDG_STATE_HOME=str(state_dir)),
        timeout=10,
    )
    assert batch.returncode == 0 and "piped-fixture" in batch.stdout, batch


def recall(binary, directory, state_dir):
    with start_session(binary, directory, state_dir) as terminal:
        terminal.expect(PROMPT)
        # Assert executed results instead of full redrawn lines: the terminal sends only the
        # changed cells when swapping two commands on the same row.
        terminal.expect(("journal-blue-ran", PROMPT), terminal.send(UP + "\r"))
        terminal.expect(("journal-red-ran", PROMPT), terminal.send(UP + UP + "\r"))
        terminal.expect(("journal-red-ran", PROMPT), terminal.send(UP + UP + DOWN + "\r"))
        terminal.expect("draft-", terminal.send('print!("draft-", "restored")'))
        terminal.expect(("draft-restored", PROMPT), terminal.send(UP + DOWN + "\r"))

        # Both matches are visible and newest-first. Changing selection and pressing Enter
        # must load the command into the editor. Editing it before submission proves which
        # entry was selected and that the first Enter did not run it.
        offset = terminal.send("\x12")
        terminal.expect((SEARCH, "journal-red", "journal-blue"), offset)
        pattern = r'^print!\("journal-(blue|red)"'
        terminal.expect("blue|red", terminal.send(pattern))
        selected = terminal.send(DOWN + "\r")
        terminal.expect(PROMPT, selected)
        terminal.expect(
            ("journal-blue-ran-edited", PROMPT),
            terminal.send(LEFT + LEFT + "-edited\r"),
        )

        # The engine matches a real newline inside a remembered command. Recalling and
        # executing this entry proves the stored command kept all of its lines.
        pattern = r'^print!\(\n"persist-",'
        terminal.expect("persist-", search(terminal, pattern))
        terminal.expect(PROMPT, terminal.send("\r"))
        terminal.expect(("persist-multi", PROMPT), terminal.send("\r"))

        # An invalid query is visible and Escape returns the user's draft intact.
        terminal.expect("cancel-", terminal.send('print!("cancel-", "restored")'))
        terminal.expect("Invalid regex", search(terminal, "["))
        terminal.expect(PROMPT, terminal.send(ESC))
        terminal.expect(("cancel-restored", PROMPT), terminal.send("\r"))

        for pattern in ("hidden-", "answer-is-private-fixture", "piped-"):
            terminal.expect("No matches", search(terminal, pattern))
            terminal.expect(PROMPT, terminal.send(ESC))
        terminal.exit_normally()


def main():
    binary = os.path.abspath(sys.argv[1])
    with tempfile.TemporaryDirectory(prefix="fava-repl-history-") as scratch:
        directory = Path(scratch)
        state_dir = directory / "shared-state"
        record(binary, directory / "first", state_dir)
        recall(binary, directory / "second", state_dir)

        # A separate state directory does not see this history.
        with start_session(binary, directory / "isolated", directory / "isolated-state") as terminal:
            terminal.expect(PROMPT)
            terminal.expect((SEARCH, "No matches"), terminal.send("\x12"))
            terminal.expect(PROMPT, terminal.send(ESC))
            terminal.exit_normally()


if __name__ == "__main__":
    main()
