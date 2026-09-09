#!/usr/bin/env python3
"""Verify absent-to-present `self` transition through the owned control socket."""

import http.client
import json
import os
import socket
import subprocess
from urllib.parse import urlsplit


def document(relay: str) -> dict[str, object]:
    parsed = urlsplit(relay)
    connection = http.client.HTTPConnection(parsed.hostname, parsed.port, timeout=2)
    connection.request("GET", "/", headers={"Accept": "application/nostr+json"})
    response = connection.getresponse()
    body = response.read()
    connection.close()
    if response.status != 200:
        raise RuntimeError(f"NIP-11 document returned HTTP {response.status}")
    return json.loads(body)


def expected_pubkey(secret: str) -> str:
    ownership = os.environ.get("FAVA_E2E_OWNERSHIP_FD")
    result = subprocess.run(
        [os.environ["FAVA_E2E_NIP01_WIRE_BIN"], "pubkey", secret], text=True,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        pass_fds=() if ownership is None else (int(ownership),), check=False,
    )
    if result.returncode:
        raise RuntimeError(result.stderr.strip())
    return result.stdout.strip()


def main() -> int:
    relay = os.environ["FAVA_E2E_NIP11_RELAY_URL"]
    if "self" in document(relay):
        raise RuntimeError("qualification relay advertised self before acknowledged control")
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as control:
        control.settimeout(2)
        control.connect(os.environ["FAVA_E2E_NIP11_CONTROL_SOCKET"])
        control.sendall(b"enable-self\n")
        if control.recv(64) != b"self-enabled\n":
            raise RuntimeError("qualification control did not acknowledge enable-self")
    if document(relay).get("self") != expected_pubkey(os.environ["FAVA_E2E_NIP11_HOST_NSEC"]):
        raise RuntimeError("qualification document self did not match the fixture host key")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
