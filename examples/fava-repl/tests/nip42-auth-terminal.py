#!/usr/bin/env python3
"""Exercise the NIP-42 auth showcase, AuthPromptCard row actions, PoolCard badges, and PID cleanup in a real PTY."""

import argparse
import os
from pathlib import Path
import re
import tempfile
import time

from terminal_pty import Terminal

ALICE_SECRET = f"{1:064x}"
ALICE_PREFIX = "79BE667E"
ALICE_PROMPT = "79be667ef9dc…> "

BOB_SECRET = f"{2:064x}"
BOB_PREFIX = "C6047F94"

ALT_DOWN = "\x1b[1;3B"
KEY_UP = "\x1b[A"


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


def approve_top_challenge_via_card(terminal: Terminal, expected_id: int) -> int:
    """Focus the expanded AuthPromptCard via Alt+Down -> Up and press `a` to approve."""
    offset = terminal.send(ALT_DOWN)
    terminal.expect(("collapse", "rows"), offset)
    offset = terminal.send(KEY_UP)
    terminal.expect(("a approve", "d decline", "p pass"), offset)
    offset = terminal.send("a")
    terminal.expect(f"$auth.approve({expected_id})", offset)
    return offset


def exercise_showcase_in_pty(binary: str, showcase: str) -> None:
    """Run the full nip42-auth showcase script inside a real terminal PTY."""
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        init = directory / "nip42-init.fava"
        init.write_text(
            f'$alice_signer = LocalSigner::try_from("{ALICE_SECRET}")\n'
            f'$bob_signer = LocalSigner::try_from("{BOB_SECRET}")\n'
        )
        with Terminal(binary, directory, ["-c", str(init), showcase]) as terminal:
            terminal.expect(
                (
                    "NIP-42 Relay Authentication Showcase",
                    "1. Auth required before REQ",
                    "2. Partial results unauthed, private events after AUTH",
                    "3. Auth required to publish (decline, then reconnect & approve)",
                    "4. Multi-account socket sharing & split on auth",
                    "5. AcceptUserRelays (NIP-65 kind 10002) silent auto-auth",
                    "6. Relay-side AUTH rejection",
                    "7. Logged-out challenge approved explicitly via approve_as",
                    "8. Verifying zero kind 22242 cache leakage",
                    "NIP-42 auth showcase passed.",
                    ALICE_PROMPT,
                ),
                timeout=30,
            )

            # Inspect PoolCard with AuthPrompt collapsed so all relays fit cleanly in 30 rows.
            offset = terminal.send("/collapse $auth\r")
            terminal.expect(
                (
                    "Relay pool",
                    f"AUTH {ALICE_PREFIX}",
                    f"AUTH {BOB_PREFIX}",
                    "AUTH REJECTED",
                    "restricted: not allowed",
                    ALICE_PROMPT,
                ),
                offset,
            )

            # Capture the last relay's PID so we can assert on_exit cleanup removes it.
            # Split the literal across two print! arguments so the echoed input does not match the output marker.
            offset = terminal.send('print!("LAST_", "PID=${__auth_relay.pid}")\r')
            terminal.expect(("LAST_PID=", ALICE_PROMPT), offset)
            rendered = terminal.rendered(offset).decode(errors="replace")
            match = re.search(r"LAST_PID=(\d+)", rendered)
            assert match is not None, f"could not extract relay PID from:\n{rendered}"
            last_pid = int(match.group(1))

            terminal.exit_normally()

        wait_pid_gone(last_pid)


def exercise_interactive_cards(binary: str) -> None:
    """Drive live AuthPromptCard keyboard approval (`a approve`) and PoolCard multi-socket split."""
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        setup = directory / "interactive-nip42.fava"
        setup.write_text(
            "\n".join(
                [
                    "$r_live = run!(\"relays/auth\", \"require-read\")",
                    "$live_pid = $__auth_relay.pid",
                    "$r_split = run!(\"relays/auth\", \"require-write\")",
                    "$split_pid = $__auth_relay.pid",
                    "$auth = AuthPrompt::new() // output=true",
                    "$fava = Fava::builder("
                    "MemoryPublicationStore::new(), "
                    "EventStore::new(MemoryStoreBackend::new(1000)), "
                    "FavaRelayPools::builder(WebSocketTransport::new())"
                    ").auth_policies([AcceptUserRelays::prepare(), $auth.policy(), Decline::prepare()]).build()",
                    "$seeder = Fava::builder("
                    "MemoryPublicationStore::new(), "
                    "EventStore::new(MemoryStoreBackend::new(100)), "
                    "FavaRelayPools::builder(WebSocketTransport::new())"
                    ").build()",
                    f'$alice_signer = LocalSigner::try_from("{ALICE_SECRET}")',
                    "$alice = $alice_signer.public_key()",
                    f'$bob_signer = LocalSigner::try_from("{BOB_SECRET}")',
                    "$bob = $bob_signer.public_key()",
                    "$fava.log_in($alice_signer)",
                    "$pool = $fava.pool().relays() // output=true",
                    "/expand $auth",
                    "/expand $pool",
                    "$seed = $seeder.publication("
                    "$seeder.publish(EventBuilder::new().kind(1).set_content(\"Hello interactive NIP-42\"))"
                    ".with_session($alice_signer).only_on_relays([$r_live]).start())",
                    "wait!($seed.record.is_terminal() == true)",
                    'print!("PIDS=${live_pid},${split_pid}") // output=true',
                    'print!("INTERACTIVE_READY") // output=true',
                ]
            )
            + "\n"
        )

        with Terminal(binary, directory, ["-c", "/dev/null", str(setup)]) as terminal:
            terminal.expect(("INTERACTIVE_READY", ALICE_PROMPT), timeout=20)
            full = terminal.rendered(0).decode(errors="replace")
            match = re.search(r"PIDS=(\d+),(\d+)", full)
            assert match is not None, f"could not extract PIDs from:\n{full}"
            live_pid, split_pid = int(match.group(1)), int(match.group(2))

            # 1. Subscribe on require-read relay -> PoolCard shows AUTH REQUESTED and AuthPromptCard shows 1 PENDING.
            offset = terminal.send(
                "$sub = $fava.subscribe({ kinds: 1, authors: [$alice] }).only_on_relays([$r_live]).start()\r"
            )
            terminal.expect(ALICE_PROMPT, offset)
            terminal.expect(("1 PENDING", "signer ready"), offset)
            terminal.expect("AUTH REQUESTED", offset)

            # 2. Approve challenge #1 via keyboard row action `a` on AuthPromptCard!
            approved_offset = approve_top_challenge_via_card(terminal, 1)
            terminal.expect(ALICE_PROMPT, approved_offset)
            terminal.expect(f"AUTH {ALICE_PREFIX}", approved_offset)
            terminal.expect("approved", approved_offset)
            terminal.line(
                'wait!($sub.event_count == 1)\rprint!("NOTE=", $sub.events.0.content)',
                ("NOTE=Hello interactive NIP-42", ALICE_PROMPT),
            )

            # 3. Share unauthenticated socket on $r_split between Alice and Bob, then split on Bob's auth!
            shared_offset = terminal.send(
                "$sa = $fava.subscribe({ kinds: 1, authors: [$bob] }).only_on_relays([$r_split]).start()\r"
                "wait!($sa.heard.eose == [$r_split])\r"
                "$sb = $fava.subscribe({ kinds: 1, authors: [$bob] }).with_session($bob_signer).only_on_relays([$r_split]).start()\r"
                "wait!($sb.heard.eose == [$r_split])\r"
                'print!("SHARED_", "COUNT=${pool.count}")\r'
            )
            terminal.expect(("SHARED_COUNT=2", ALICE_PROMPT), shared_offset)
            terminal.expect("2 OF 2 CONNECTED", shared_offset)

            # Bob publishes on $r_split -> mixed-identity proactive challenge #2 pops up on AuthPromptCard.
            offset = terminal.send(
                "$pb = $fava.publication($fava.publish(EventBuilder::new().kind(1).set_content(\"Bob splits socket\"))"
                ".with_session($bob_signer).only_on_relays([$r_split]).start())\r"
            )
            terminal.expect(ALICE_PROMPT, offset)
            terminal.expect(("1 PENDING", "needs signer"), offset)
            terminal.expect("AUTH REQUESTED", offset)

            # Pass the anonymous mixed-identity challenge via keyboard `p`, then approve non-logged-in Bob's challenge #3 via approve_as!
            offset = terminal.send(ALT_DOWN)
            terminal.expect(("collapse", "rows"), offset)
            offset = terminal.send(KEY_UP)
            terminal.expect(("d decline", "p pass"), offset)
            offset = terminal.send("p")
            terminal.expect(("$auth.pass(2)", ALICE_PROMPT), offset)
            terminal.expect(("1 PENDING", "needs signer"), offset)

            bob_offset = terminal.send("$auth.approve_as(3, $bob_signer)\r")
            terminal.expect(ALICE_PROMPT, bob_offset)
            terminal.expect(f"AUTH {BOB_PREFIX}", bob_offset)

            # Alice opens a new subscription on $r_split -> PoolCard splits to 3 connected sockets!
            split_offset = terminal.send(
                "$sa2 = $fava.subscribe({ kinds: 1, authors: [$alice] }).only_on_relays([$r_split]).start()\r"
                "wait!($sa2.heard.eose == [$r_split])\r"
                'print!("SPLIT_", "COUNT=${pool.count}")\r'
            )
            terminal.expect(("SPLIT_COUNT=3", ALICE_PROMPT), split_offset)
            terminal.expect("3 OF 3 CONNECTED", split_offset)

            terminal.exit_normally()

        wait_pid_gone(live_pid)
        wait_pid_gone(split_pid)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    args = parser.parse_args()
    exercise_showcase_in_pty(args.binary, args.showcase)
    exercise_interactive_cards(args.binary)


if __name__ == "__main__":
    main()
