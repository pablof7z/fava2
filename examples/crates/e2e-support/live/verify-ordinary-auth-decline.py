#!/usr/bin/env python3
"""Exercise the audited no-AUTH ordinary-auth-decline fixture."""

import argparse
import json
import os
import subprocess

from relay_inspection import WebSocket


def sign_auth(challenge, relay):
    ownership = os.environ.get("FAVA_E2E_OWNERSHIP_FD")
    completed = subprocess.run(
        [os.environ["FAVA_E2E_NIP01_WIRE_BIN"], "sign-auth"],
        input=json.dumps({"secret_key": "1" * 64, "relay": relay, "challenge": challenge}),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        pass_fds=() if ownership is None else (int(ownership),),
        check=False,
    )
    if completed.returncode:
        raise RuntimeError(f"could not sign AUTH: {completed.stderr.strip()}")
    return json.loads(completed.stdout)


def challenge(socket_client):
    frame = socket_client.receive_json()
    if not isinstance(frame, list) or len(frame) != 2 or frame[0] != "AUTH":
        raise RuntimeError(f"fixture did not issue an AUTH challenge: {frame!r}")
    return str(frame[1])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--violate", action="store_true")
    args = parser.parse_args()
    relay = os.environ["FAVA_E2E_AUTH_RELAY_URL"]
    if args.violate:
        socket_client = WebSocket(relay, 2)
        try:
            socket_client.send_json(["AUTH", sign_auth(challenge(socket_client), relay)])
        finally:
            socket_client.close()
        return
    for _ in range(3):
        socket_client = WebSocket(relay, 2)
        try:
            challenge(socket_client)
        finally:
            socket_client.close()


if __name__ == "__main__":
    main()
