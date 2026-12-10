#!/usr/bin/env python3
"""Exercise persistent recall and regex selection through the fava-repl terminal."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from terminal_pty import Terminal


PROMPT = "fava> "
SEARCH = "History regex:"
UP = "\x1b[A"
DOWN = "\x1b[B"
LEFT = "\x1b[D"
RIGHT = "\x1b[C"
HOME = "\x1b[H"
ESC = "\x1b"


def start_session(binary, directory, state_dir, *args):
    directory.mkdir()
    return Terminal(binary, directory, ["-c", "/dev/null", *args], state_dir=state_dir)


def search(terminal, pattern):
    terminal.expect(SEARCH, terminal.send("\x12"))
    return terminal.send(pattern)


def seed_history(state_dir, *commands):
    history = state_dir / "fava-repl" / "history.jsonl"
    history.parent.mkdir(parents=True)
    history.write_text("".join(json.dumps(command) + "\n" for command in commands))


def jump(binary, directory, state_dir):
    older = 'print!("journal-nsec", "-older")'
    neighbor = 'print!("neighbor", "-ran")'
    newer = 'print!("journal-nsec", "-newer")'
    seed_history(state_dir, older, neighbor, newer)
    with start_session(binary, directory, state_dir) as terminal:
        terminal.expect(PROMPT)
        opened = terminal.send("\x12")
        terminal.expect((SEARCH, "> ☐ " + newer, "☐ " + neighbor), opened)
        assert "›".encode() not in terminal.rendered(opened)
        assert b"unknownsession" not in terminal.rendered(opened)
        terminal.expect(PROMPT, terminal.send(ESC))
        terminal.expect("nsec", search(terminal, "nsec"))
        terminal.expect("> " + older + " ›", terminal.send(HOME + DOWN))
        terminal.expect(("‹ nsec", SEARCH, "> ☐ " + neighbor), terminal.send(RIGHT + UP))
        terminal.expect((SEARCH + "nsec", "> " + older + " ›"), terminal.send(LEFT))
        terminal.expect(("journal-nsec", "> " + newer + " ›"), terminal.send("journal-"))
        terminal.expect(PROMPT, terminal.send(DOWN + "\r"))
        terminal.expect(("journal-nsec-older", PROMPT), terminal.send("\r"))
        terminal.exit_normally()


def replay(binary, directory, state_dir):
    ask = '$replay_answer = input!("Replay answer") // output=false'
    skip = 'print!("removed", "-ran")'
    multiline = 'print!(\n$replay_answer,\n"-done")'
    preview = multiline.replace("\n", " ⏎ ")
    seed_history(state_dir, skip, multiline, ask)
    with start_session(binary, directory, state_dir) as terminal:
        terminal.expect(PROMPT)
        terminal.expect(SEARCH, terminal.send("\x12"))
        terminal.expect((SEARCH, "☑", "Added commands", "1. " + ask), terminal.send(" "))

        terminal.expect("> " + skip, terminal.send(DOWN + DOWN))
        terminal.expect((SEARCH, "☑", "2. " + skip), terminal.send(" "))
        terminal.expect("> " + preview, terminal.send(UP))
        terminal.expect(
            (SEARCH, "1. " + ask, "2. " + skip, "3. " + preview), terminal.send(" ")
        )
        terminal.expect("> " + skip, terminal.send(DOWN))
        terminal.expect((SEARCH, "1. " + ask, "2. " + preview), terminal.send(" "))

        submitted = terminal.send("\r")
        terminal.expect("Replay answer>", submitted)
        terminal.line(
            'replay-value\rprint!($replay_answer, "-typed")',
            ("replay-value-done", "replay-value-typed", PROMPT),
        )
        assert b"removed-ran" not in terminal.rendered(submitted)

        terminal.expect("draft-", terminal.send('print!("draft-", "kept")'))
        terminal.expect(SEARCH, terminal.send("\x12"))
        terminal.expect("Added commands", terminal.send(" "))
        terminal.expect(PROMPT, terminal.send(ESC))
        terminal.expect(("draft-kept", PROMPT), terminal.send("\r"))
        terminal.exit_normally()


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
    history = state_dir / "fava-repl" / "history.jsonl"
    first_session = json.loads(history.read_text().splitlines()[-1])["session"]
    with start_session(binary, directory, state_dir) as terminal:
        terminal.expect(PROMPT)
        # Assert executed results instead of full redrawn lines: the terminal sends only the
        # changed cells when swapping two commands on the same row.
        terminal.expect(("journal-blue-ran", PROMPT), terminal.send(UP + "\r"))
        second_session = json.loads(history.read_text().splitlines()[-1])["session"]
        assert first_session != second_session
        terminal.expect(("journal-red-ran", PROMPT), terminal.send(UP + UP + UP + "\r"))
        terminal.expect(("journal-red-ran", PROMPT), terminal.send(UP + UP + DOWN + "\r"))
        terminal.expect("draft-", terminal.send('print!("draft-", "restored")'))
        terminal.expect(("draft-restored", PROMPT), terminal.send(UP + DOWN + "\r"))

        # Both matches are visible and newest-first. Changing selection and pressing Enter
        # must load the command into the editor. Editing it before submission proves which
        # entry was selected and that the first Enter did not run it.
        offset = terminal.send("\x12")
        terminal.expect((SEARCH, "journal-red", second_session, "journal-blue", first_session), offset)
        for session in (first_session, second_session):
            assert re.search(rb"\x1b\[2m *" + re.escape(session.encode()), terminal.output[offset:])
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


def showcase_history(binary, directory, state_dir):
    name = "simple-groups-chat"
    paths = [directory / key / f"{name}.fava" for key in ("first", "second")]
    for path in paths:
        path.parent.mkdir(parents=True)
        path.write_text("# Startup script\n")
    for key, path in zip(("same", "different"), paths):
        with start_session(binary, directory / key, state_dir, str(path)) as terminal:
            terminal.expect(PROMPT)
            terminal.line(f'print!("{key}", "-showcase")', (f"{key}-showcase", PROMPT))
            terminal.exit_normally()

    history = state_dir / "fava-repl" / "history.jsonl"
    matches, differs = [json.loads(row) for row in history.read_text().splitlines()]
    assert matches["showcase"] == str(paths[0].resolve())
    assert differs["showcase"] == str(paths[1].resolve())

    for key, args in (("with-showcase", (f"../first/{name}.fava",)), ("no-showcase", ())):
        with start_session(binary, directory / key, state_dir, *args) as terminal:
            terminal.expect(PROMPT)
            offset = terminal.send("\x12")
            terminal.expect((SEARCH, name, differs["session"], name, matches["session"]), offset)
            raw = terminal.output[offset:]
            assert f"{name}.fava".encode() not in raw
            assert str(directory).encode() not in raw
            dim = rb"\x1b\[2m"
            assert re.search(dim + rb" *" + re.escape(f"{name}  {differs['session']}".encode()), raw)
            accent = rb"\x1b\[38;5;147(?:;\d+)*m"
            style = accent if args else dim
            same_label = re.escape(f"{name}  {matches['session']}".encode())
            assert re.search(style + rb" *" + same_label, raw), (key, raw)
            terminal.expect(PROMPT, terminal.send(ESC))
            terminal.exit_normally()


def main():
    os.environ.pop("NO_COLOR", None)
    binary = os.path.abspath(sys.argv[1])
    with tempfile.TemporaryDirectory(prefix="fava-repl-history-") as scratch:
        directory = Path(scratch)
        state_dir = directory / "shared-state"
        record(binary, directory / "first", state_dir)
        recall(binary, directory / "second", state_dir)
        jump(binary, directory / "jump", directory / "jump-state")
        replay(binary, directory / "replay", directory / "replay-state")
        showcase_history(binary, directory / "showcases", directory / "showcase-state")

        # A separate state directory does not see this history.
        with start_session(binary, directory / "isolated", directory / "isolated-state") as terminal:
            terminal.expect(PROMPT)
            terminal.expect((SEARCH, "No matches"), terminal.send("\x12"))
            terminal.expect(PROMPT, terminal.send(ESC))
            terminal.exit_normally()


if __name__ == "__main__":
    main()
