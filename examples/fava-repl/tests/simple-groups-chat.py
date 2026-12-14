#!/usr/bin/env python3
"""Drive two actual fava-repl terminals against an ordinary or an enforcing test relay."""

import argparse
import contextlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from terminal_pty import Terminal

GROUP = "terminal-chat"
OWNER = f"{1:064x}"
PEER = f"{2:064x}"
INVITEE = f"{3:064x}"
OWNER_PUBKEY = "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
OWNER_KEY = "79be667ef9dc…"
PEER_KEY = "c6047f9441ed…"
OWNER_SHORT = "79be667e…16f81798"
PEER_SHORT = "c6047f94…5c709ee5"
INVITEE_KEY = "f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"
INVITEE_SHORT = "f9308a01…bce036f9"


def chat_terminal(binary, showcase, directory, secret, label):
    init = directory / f"{label}.fava"
    init.write_text(f'$chat_signer = LocalSigner::try_from("{secret}")\n')
    return Terminal(binary, directory, ["-c", str(init), showcase])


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
            owner = terminals.enter_context(chat_terminal(binary, showcase, directory, OWNER, "owner"))
            peer = terminals.enter_context(chat_terminal(binary, showcase, directory, PEER, "peer"))
            owner_prompt = f"{OWNER_KEY}> "
            peer_prompt = f"{PEER_KEY}> "
            owner.expect(owner_prompt)
            peer.expect(peer_prompt)
            owner.command(
                "/help",
                "/chat", "Chat in a channel by ID or name. Use /chat stop to leave.",
                "/connect", "Choose a relay and start finding groups",
                "/create", "Create and select a group once the relay accepts",
                "/info", "Show a channel’s metadata, admins, and members.",
                "/invite", "Add a member to the selected group by public key",
                "/join", "Request to join a group and select it once accepted",
                "/list-groups", "Show discovered groups and their access status",
                "/profile", "Edit and publish your profile",
                owner_prompt,
            )
            owner.command("/profile", "No relay is available to read your profile.", owner_prompt)
            owner.command("/help extra", "takes no arguments", owner_prompt)
            owner.command("/connect", "Usage: /connect <relay-url>", owner_prompt)
            owner.command(f"/connect {relay} extra", "Usage: /connect <relay-url>", owner_prompt)
            owner.command(
                "/list-groups", "Select a relay with /connect <relay-url> first.", owner_prompt,
            )
            owner.command("/list-groups extra", "Usage: /list-groups", owner_prompt)
            owner.command("/create", "Usage: /create <group-id>", owner_prompt)
            owner.command("/join", "Usage: /join <group-id> [invite-code]", owner_prompt)
            for action in ("/create", "/join"):
                owner.command(
                    f"{action} {GROUP}", "Select a relay with /connect <relay-url> first.",
                    owner_prompt,
                )
            owner.command(f"/connect {relay}", f"Finding groups on {relay}", owner_prompt)
            peer.command(f"/connect {relay}", f"Finding groups on {relay}", peer_prompt)
            if not enforcing:
                owner.command(
                    '/profile name="Group Owner"',
                    "Publishing profile…", "delivered to 1 of 1 relays", owner_prompt,
                )
                batch(
                    binary, directory, relay,
                    f'$author = LocalSigner::try_from("{OWNER}").public_key()\n'
                    '$profile = $fava.subscribe({ kinds: 0, authors: $author }).only_on_relays([$relay]).start()\n'
                    'wait!($profile.heard.eose.count == 1)\n'
                    'assert_eq!($profile.event_count, 1)\n'
                    'assert_eq!($profile.events.0.content, "{\\"name\\":\\"Group Owner\\"}")\n',
                )
            owner.command(
                "/list-groups", "Hosted groups · 0 groups", "No groups discovered yet", owner_prompt,
            )
            owner.send(f'$alice = LocalSigner::try_from("{INVITEE}").public_key()\r')
            owner.command(
                "/invite $alice", "Select a group with /create or /join first.", owner_prompt,
            )
            for action in ("/chat", "/info"):
                owner.command(action, "Specify a channel by ID or name.", owner_prompt)
            owner.command(f"/create {GROUP}", f"Creating {GROUP}", f"Created {GROUP}", owner_prompt)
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
                    '$closed = EventBuilder::new().kind(39000).tag(["d", "closed-room"]).tag(["name", "Closed Room"]).tag(["parent", $group_id]).tag(["closed"])\n'
                    '$sent = $fava.publish($closed).only_on_relays([$relay]).start()\n'
                    'wait!($fava.publication($sent).record.is_terminal() == true)\n'
                    'assert_eq!($fava.publication($sent).record.accepted_relays().count, 1)\n'
                    f'$admins = EventBuilder::new().kind(39001).tag(["d", $group_id]).tag(["p", "{OWNER_PUBKEY}", "moderator"])\n'
                    '$sent = $fava.publish($admins).only_on_relays([$relay]).start()\n'
                    'wait!($fava.publication($sent).record.accepted_relays().count == 1)\n'
                    f'$members = EventBuilder::new().kind(39002).tag(["d", $group_id]).tag(["p", "{INVITEE_KEY}"])\n'
                    '$sent = $fava.publish($members).only_on_relays([$relay]).start()\n'
                    'wait!($fava.publication($sent).record.accepted_relays().count == 1)\n',
                )
            owner.line(
                'wait!($hosted.live.count == 2)\r'
                'print!("Discovered groups: ${hosted.live.count}")',
                "Discovered groups: 2",
            )
            rows = [f"{GROUP}  Open"]
            if not enforcing:
                rows.insert(0, "Closed Room  closed-room  Closed")
            owner.command("/list-groups", "Hosted groups · 2 groups", *rows, owner_prompt)
            if not enforcing:
                owner.command(
                    "/info", "Metadata", "Open", "Admins · 1 admin", "Group Owner", "moderator",
                    "Members · 1 member", INVITEE_SHORT, owner_prompt,
                )
                owner.command(
                    '/info "Closed Room"', "Closed Room", "Closed", "Admins",
                    "Unavailable from this relay", "Members", "Unavailable from this relay",
                    owner_prompt,
                )
                owner.command(f'/chat "#{GROUP}/Closed Room"', "closed-room> ")
                owner.command("/chat stop", owner_prompt)
                owner.command(f"/chat {GROUP}", f"{GROUP}> ")
                owner.command("/chat stop", owner_prompt)
            peer.command(f"/chat {GROUP}", f"{GROUP}> ")
            peer.command("/chat stop", peer_prompt)
            peer.command(f"/join {GROUP}", f"Joining {GROUP}", f"Joined {GROUP}", peer_prompt)
            if enforcing:
                peer.command("/join closed-room", "group is closed, you need an invite code", peer_prompt)
                peer.line(
                    '$current_group = $group.id()\rprint!("Selected group is ${current_group}")',
                    f"Selected group is {GROUP}",
                )
            owner.command("/invite", "Usage: /invite <public-key>", owner_prompt)
            owner.command(
                "/invite $alice", f"Adding member to {GROUP}",
                f"Added member {INVITEE_KEY} to {GROUP}", owner_prompt,
            )
            owner.command("/chat a b", "Usage: /chat [channel]", owner_prompt)

            # Both sides observe the group over independent sessions.
            owner.command("/chat", f"{GROUP}> ")
            peer.command("/chat", f"{GROUP}> ")
            draft = owner.send("draft#$alice\x1b[D\x1b[D")
            owner.expect("draft#$alice", draft)
            peer.send("first incoming message\rsecond incoming message\r")
            owner.expect(f"{PEER_SHORT}: first incoming message", draft)
            owner.expect(f"{PEER_SHORT}: second incoming message", draft)
            sent = "draft#$ali!ce"
            owner.send("!\r")
            expected_owner = "Group Owner" if not enforcing else OWNER_SHORT
            peer.expect(f"{expected_owner}: {sent}")

            owner.command("/chat stop", owner_prompt)
            owner.line(
                'wait!($fava.pool().relay($relay).subscriptions().count == 1)\r'
                '$reads = $fava.pool().relay($relay).subscriptions().count\r'
                'print!("Reads after chat: ${reads}")',
                "Reads after chat: 1",
            )
            peer.command("/chat stop", peer_prompt)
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
                'wait!($members.live != null)\n'
                'wait!($members.live.members.count == 3)\n'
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
            [sys.executable, args.supervisor, "--profile", "nip29" if args.enforcing else "ordinary", "--relay-bin",
             args.ordinary_relay, "--", sys.executable, os.path.abspath(__file__),
             args.binary, args.showcase, "--relay", "{relay}"] + (["--enforcing"] if args.enforcing else []),
            check=True,
        )
        return
    parser.error("provide a relay address or the ordinary fixture executable and supervisor")


if __name__ == "__main__":
    main()
