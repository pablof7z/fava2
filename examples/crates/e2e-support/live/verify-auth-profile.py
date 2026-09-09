#!/usr/bin/env python3
"""Exercise one shared NIP-42 fixture through its public wire endpoint."""

from __future__ import annotations

import json
import os
from pathlib import Path
import socket
import subprocess
import sys

from relay_inspection import WebSocket


def sign_auth(challenge: str, relay: str) -> dict[str, object]:
    ownership = os.environ.get("FAVA_E2E_OWNERSHIP_FD")
    pass_fds = () if ownership is None else (int(ownership),)
    request = {
        "secret_key": "1" * 64,
        "relay": relay,
        "challenge": challenge,
    }
    completed = subprocess.run(
        [os.environ["FAVA_E2E_NIP01_WIRE_BIN"], "sign-auth"],
        input=json.dumps(request),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        pass_fds=pass_fds,
        check=False,
    )
    if completed.returncode:
        raise RuntimeError(f"could not sign AUTH: {completed.stderr.strip()}")
    return json.loads(completed.stdout)


def main() -> int:
    relay = os.environ["FAVA_E2E_AUTH_RELAY_URL"]
    mode = os.environ["FAVA_E2E_AUTH_MODE"]
    socket_client = WebSocket(relay, 2)
    try:
        challenge = socket_client.receive_json()
        if not isinstance(challenge, list) or len(challenge) != 2 or challenge[0] != "AUTH":
            raise RuntimeError(f"fixture did not issue an AUTH challenge: {challenge!r}")
        event = sign_auth(str(challenge[1]), relay)
        socket_client.send_json(["AUTH", event])
        if mode == "silence":
            try:
                socket_client.receive_json()
            except socket.timeout:
                return 0
            raise RuntimeError("silence fixture answered AUTH")
        answer = socket_client.receive_json()
        if not isinstance(answer, list) or len(answer) < 4 or answer[:2] != ["OK", event["id"]]:
            raise RuntimeError(f"fixture returned the wrong AUTH response: {answer!r}")
        if mode == "accept" and answer[2] is True:
            return 0
        if mode == "reject" and answer[2] is False and str(answer[3]).startswith("error:"):
            return 0
        if mode == "accept-refuse" and answer[2] is False and str(answer[3]).startswith("restricted:"):
            return 0
        raise RuntimeError(f"fixture returned the wrong {mode} result: {answer!r}")
    finally:
        socket_client.close()


if __name__ == "__main__":
    raise SystemExit(main())
