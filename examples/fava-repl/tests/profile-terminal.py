#!/usr/bin/env python3
"""Exercise the profile command on the normal terminal through a disposable relay."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from terminal_pty import Terminal


OWNER = f"{1:064x}"
OWNER_KEY = "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
OWNER_PROMPT = "79be667ef9dc…> "
NEW_ACCOUNT = f"{2:064x}"
NEW_KEY = "c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5"
NEW_PROMPT = "c6047f9441ed…> "
SEED = {"name": "Seed Name", "about": "Seed Bio", "some-field": "keep", "unrelated": 7}
SEED_TAG = ["client", "terminal-fixture"]
FORM_FOOTER = "Enter submit · Esc cancel"


def batch(binary, directory, relay, commands):
    run = subprocess.run(
        [binary, "-c", "/dev/null", "--var", f"relay={relay}"],
        input='run!("plain")\n' + commands,
        text=True,
        capture_output=True,
        cwd=directory,
        env=dict(os.environ, XDG_CONFIG_HOME=str(directory)),
        timeout=35,
    )
    assert run.returncode == 0, run.stdout + run.stderr
    return run.stdout


def seed_profile(binary, directory, relay):
    batch(
        binary, directory, relay,
        f'$fava.log_in(LocalSigner::try_from("{OWNER}"))\n'
        f'$draft = EventBuilder::new().kind(0).created_at(1).set_content({json.dumps(json.dumps(SEED))})\n'
        f'$draft = $draft.tag({json.dumps(SEED_TAG)})\n'
        '$publication = $fava.publication($fava.publish($draft).only_on_relays([$relay]).start())\n'
        'wait!($publication.snapshot().finished() == true)\n'
        '$publication.snapshot().require_accepted($relay)\n',
    )


def read_profile(binary, directory, relay, author, fields, tag=None):
    # Each batch process starts with a fresh event store, independent of the editor.
    result = batch(
        binary, directory, relay,
        f'$read = $fava.subscribe({{kinds: 0, authors: ["{author}"]}}).only_on_relays([$relay]).start()\n'
        'wait!($read.heard.eose.count == 1)\n'
        'assert_eq!($read.event_count, 1)\n'
        '$read.events.0 // output=true\n',
    )
    event = json.loads(result)
    assert event["kind"] == 0 and event["pubkey"] == author, event
    assert json.loads(event["content"]) == fields, event
    if tag is not None:
        assert tag in event["tags"], event
    return event


def profile_terminal(binary, showcase, directory, relay, secret):
    init = directory / "profile-init.fava"
    init.write_text(f'$profile_signer = LocalSigner::try_from("{secret}")\n')
    return Terminal(binary, directory, ["-c", str(init), "--var", f"relay={relay}", showcase])


def after(event):
    # Replaceable events share one-second timestamps. Separate successive test publications
    # so the relay's same-timestamp tie-break does not select a different event.
    time.sleep(max(0, event["created_at"] + 1 - time.time()))


def assert_no_publication(terminal, offset):
    assert b"Publishingprofile" not in terminal.rendered(offset), terminal.rendered(offset)


def edit_existing(binary, showcase, directory, relay):
    seed_profile(binary, directory, relay)
    seed = read_profile(binary, directory, relay, OWNER_KEY, SEED, SEED_TAG)
    with profile_terminal(binary, showcase, directory, relay, OWNER) as terminal:
        terminal.expect(OWNER_PROMPT)
        terminal.command("/help", "/profile", "Edit and publish your profile", OWNER_PROMPT)
        terminal.line("/profile", ("Name: Seed Name", "Bio: Seed Bio", FORM_FOOTER))

        # Name starts focused. The resulting fields prove where each navigation key went.
        submitted = terminal.send("\x1b[B down\x1b[A up\t tab\x1b[Z back-tab\r")
        terminal.expect(("Publishing profile…", "delivered to 1 of 1 relays", OWNER_PROMPT), submitted)
        edited = SEED | {"name": "Seed Name up back-tab", "about": "Seed Bio down tab"}
        form = read_profile(binary, directory, relay, OWNER_KEY, edited, SEED_TAG)
        assert form["id"] != seed["id"], form
        after(form)

        inline_name = 'New "Quoted" Name'
        inline_custom = "custom=value with spaces"
        command = f"/profile name={json.dumps(inline_name)} some-field={json.dumps(inline_custom)}"
        submitted = terminal.send(command + "\r")
        terminal.expect(("Publishing profile…", "delivered to 1 of 1 relays", OWNER_PROMPT), submitted)
        assert b"Entersubmit" not in terminal.rendered(submitted), terminal.rendered(submitted)
        edited |= {"name": inline_name, "some-field": inline_custom}
        inline = read_profile(binary, directory, relay, OWNER_KEY, edited, SEED_TAG)
        assert inline["id"] != form["id"], inline
        after(inline)

        terminal.line("/profile", (f"Name: {inline_name}", f'Bio: {edited["about"]}', FORM_FOOTER))
        canceled = terminal.send(" unsubmitted\x1b")
        terminal.expect(("Canceled.", OWNER_PROMPT), canceled)
        assert_no_publication(terminal, canceled)

        terminal.line("/profile", FORM_FOOTER)
        unchanged = terminal.send("\r")
        terminal.expect(("No changes.", OWNER_PROMPT), unchanged)
        assert_no_publication(terminal, unchanged)

        for command, message in [
            ("/profile broken", "expected key=value arguments"),
            ("/profile name=one name=two", "field `name` was supplied more than once"),
        ]:
            offset = terminal.send(command + "\r")
            terminal.expect((message, OWNER_PROMPT), offset)
            assert_no_publication(terminal, offset)
        still_latest = read_profile(binary, directory, relay, OWNER_KEY, edited, SEED_TAG)
        assert still_latest["id"] == inline["id"], still_latest
        terminal.exit_normally()


def exercise(binary, showcase, relay, closing):
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        with Terminal(binary, directory, ["-c", "/dev/null"]) as terminal:
            terminal.expect("fava> ")
            terminal.command("/help", "/profile", "Edit and publish your profile", "fava> ")
            offset = terminal.send("/profile name=NoFava\r")
            terminal.expect(("Sign in before editing your profile.", "fava> "), offset)
            assert_no_publication(terminal, offset)
            terminal.exit_normally()

        unsigned = directory / "unsigned.fava"
        unsigned.write_text('run!("plain")\n')
        with Terminal(binary, directory, ["-c", str(unsigned)]) as terminal:
            terminal.expect("fava> ")
            offset = terminal.send("/profile name=NoSigner\r")
            terminal.expect(("Sign in before editing your profile.", "fava> "), offset)
            assert_no_publication(terminal, offset)
            terminal.exit_normally()

        invalid = directory / "invalid.fava"
        invalid.write_text(
            'command!("temporary", "temporary.fava")\n'
            'command!("profile", "duplicate.fava")\n'
        )
        with Terminal(binary, directory, ["-c", "/dev/null", str(invalid)]) as terminal:
            terminal.expect(("`/profile` is already registered", "fava> "))
            terminal.command("/help", "/profile", "Edit and publish your profile", "fava> ")
            terminal.command("/temporary", "is not a terminal instruction", "fava> ")
            terminal.exit_normally()

        edit_existing(binary, showcase, directory, relay)
        with profile_terminal(binary, showcase, directory, relay, NEW_ACCOUNT) as terminal:
            terminal.expect(NEW_PROMPT)
            terminal.line("/profile", ("Name:", "Bio:", FORM_FOOTER))
            submitted = terminal.send("First Name\tFirst Bio\r")
            terminal.expect(("Publishing profile…", "delivered to 1 of 1 relays", NEW_PROMPT), submitted)
            read_profile(binary, directory, relay, NEW_KEY, {"name": "First Name", "about": "First Bio"})
            terminal.exit_normally()

        with profile_terminal(binary, showcase, directory, closing, OWNER) as terminal:
            terminal.expect(OWNER_PROMPT)
            offset = terminal.send("/profile name=Unavailable\r")
            terminal.expect(("Could not read your profile", "rate-limited: slow down", OWNER_PROMPT), offset)
            assert_no_publication(terminal, offset)
            assert b"Entersubmit" not in terminal.rendered(offset), terminal.rendered(offset)
            terminal.exit_normally()


def exercise_refusal(binary, showcase, relay, refuse):
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        seed_profile(binary, directory, relay)
        with profile_terminal(binary, showcase, directory, relay, OWNER) as terminal:
            terminal.expect(OWNER_PROMPT)
            terminal.line("/profile", ("Name: Seed Name", "Bio: Seed Bio", FORM_FOOTER))
            canceled = terminal.send("\x1b")
            terminal.expect(("Canceled.", OWNER_PROMPT), canceled)

            # This fixture answers EVENT but not REQ, so add it after caching the base profile.
            terminal.line(
                f'$fava.router("AppRouter").add("{refuse}")\rprint!("Refusing relay added")',
                ("Refusing relay added", OWNER_PROMPT),
            )
            submitted = terminal.send("/profile name=Partial\r")
            terminal.expect((
                "Publishing profile…", "delivered to 1 of 2 relays", "refused by owned fixture",
                OWNER_PROMPT,
            ), submitted)
            read_profile(binary, directory, relay, OWNER_KEY, SEED | {"name": "Partial"}, SEED_TAG)
            terminal.exit_normally()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    parser.add_argument("--relay")
    parser.add_argument("--closing")
    parser.add_argument("--refuse")
    parser.add_argument("--ordinary-relay", type=os.path.abspath)
    parser.add_argument("--supervisor", type=os.path.abspath)
    args = parser.parse_args()
    if args.relay and args.refuse:
        exercise_refusal(args.binary, args.showcase, args.relay, args.refuse)
    elif args.relay and args.closing:
        exercise(args.binary, args.showcase, args.relay, args.closing)
    elif args.ordinary_relay and args.supervisor:
        subprocess.run(
            [sys.executable, args.supervisor, "--profile", "feed", "--relay-bin",
             args.ordinary_relay, "--", sys.executable, os.path.abspath(__file__),
             args.binary, args.showcase, "--relay", "{relay}", "--closing", "{closing}"],
            check=True,
        )
    else:
        parser.error("provide relay addresses or the ordinary fixture executable and supervisor")


if __name__ == "__main__":
    main()
