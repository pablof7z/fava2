#!/usr/bin/env python3
"""Prove the shared stale/reconnect NIP-42 fixture over its public wire."""

from __future__ import annotations

import json
import os
import subprocess

from relay_inspection import InspectionError, WebSocket


def sign_auth(challenge: str, relay: str) -> dict[str, object]:
    ownership = os.environ.get("FAVA_E2E_OWNERSHIP_FD")
    pass_fds = () if ownership is None else (int(ownership),)
    completed = subprocess.run(
        [os.environ["FAVA_E2E_NIP01_WIRE_BIN"], "sign-auth"],
        input=json.dumps({"secret_key": "1" * 64, "relay": relay, "challenge": challenge}),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        pass_fds=pass_fds,
        check=False,
    )
    if completed.returncode:
        raise RuntimeError(f"could not sign AUTH: {completed.stderr.strip()}")
    return json.loads(completed.stdout)


def challenge(socket_client: WebSocket) -> str:
    frame = socket_client.receive_json()
    if not isinstance(frame, list) or len(frame) != 2 or frame[0] != "AUTH":
        raise RuntimeError(f"fixture did not issue an AUTH challenge: {frame!r}")
    return str(frame[1])


def require_closed(socket_client: WebSocket, subscription: str) -> None:
    frame = socket_client.receive_json()
    if (
        not isinstance(frame, list)
        or len(frame) < 3
        or frame[:2] != ["CLOSED", subscription]
        or not str(frame[2]).startswith("auth-required:")
    ):
        raise RuntimeError(f"fixture did not reject unauthenticated REQ: {frame!r}")


def main() -> int:
    relay = os.environ["FAVA_E2E_AUTH_RELAY_URL"]
    first = WebSocket(relay, 2)
    try:
        first_challenge = challenge(first)
        first.send_json(["REQ", "attempt-one", {"kinds": [1]}])
        require_closed(first, "attempt-one")
        try:
            first.receive_json()
        except InspectionError:
            pass
        else:
            raise RuntimeError("attempt one stayed open after its rejected request")
    finally:
        first.close()

    second = WebSocket(relay, 2)
    try:
        second_challenge = challenge(second)
        if second_challenge == first_challenge:
            raise RuntimeError("reconnect reused the first connection's challenge")
        subscription = "replacement-request"
        event_filter = {"kinds": [1], "limit": 1}
        second.send_json(["REQ", subscription, event_filter])
        require_closed(second, subscription)
        stale_auth = sign_auth(second_challenge, relay)
        second.send_json(["AUTH", stale_auth])
        current_challenge = challenge(second)
        if current_challenge == second_challenge:
            raise RuntimeError("fixture reused the replacement connection's challenge")
        current_auth = sign_auth(current_challenge, relay)
        if current_auth["id"] == stale_auth["id"]:
            raise RuntimeError("fixture signer produced duplicate AUTH event ids")
        second.send_json(["AUTH", current_auth])
        stale_answer = second.receive_json()
        witness_challenge = challenge(second)
        witness_auth = sign_auth(witness_challenge, relay)
        if witness_auth["id"] in {stale_auth["id"], current_auth["id"]}:
            raise RuntimeError("fixture signer produced a duplicate witness AUTH event id")
        second.send_json(["AUTH", witness_auth])
        current_answer = second.receive_json()
        second.send_json(["REQ", subscription, event_filter])
        terminal = second.receive_json()
        if stale_answer[:3] != ["OK", stale_auth["id"], True]:
            raise RuntimeError(f"fixture did not acknowledge superseded AUTH first: {stale_answer!r}")
        if current_answer[:3] != ["OK", witness_auth["id"], True]:
            raise RuntimeError(f"fixture did not acknowledge current AUTH C: {current_answer!r}")
        if terminal != ["EOSE", subscription]:
            raise RuntimeError(f"fixture did not complete the actual resumed request: {terminal!r}")
        return 0
    finally:
        second.close()


if __name__ == "__main__":
    raise SystemExit(main())
