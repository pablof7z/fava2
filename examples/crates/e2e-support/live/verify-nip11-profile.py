#!/usr/bin/env python3
"""Verify the shared reactive-feed NIP-11 proxy endpoints."""

import http.client
import json
import os
import subprocess
from urllib.parse import urlsplit

from relay_inspection import WebSocket


def pubkey(secret: str) -> str:
    ownership = os.environ.get("FAVA_E2E_OWNERSHIP_FD")
    pass_fds = () if ownership is None else (int(ownership),)
    result = subprocess.run(
        [os.environ["FAVA_E2E_NIP01_WIRE_BIN"], "pubkey", secret],
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        pass_fds=pass_fds,
        check=False,
    )
    if result.returncode:
        raise RuntimeError(f"could not derive expected NIP-11 key: {result.stderr.strip()}")
    return result.stdout.strip()


def verify(relay_name: str, secret_name: str) -> None:
    relay = os.environ[relay_name]
    expected = pubkey(os.environ[secret_name])
    parsed = urlsplit(relay)
    connection = http.client.HTTPConnection(parsed.hostname, parsed.port, timeout=2)
    connection.request("GET", "/", headers={"Accept": "application/nostr+json"})
    response = connection.getresponse()
    body = response.read()
    connection.close()
    if response.status != 200:
        raise RuntimeError(f"{relay_name} NIP-11 request failed: HTTP {response.status}")
    document = json.loads(body)
    if document.get("self") != expected:
        raise RuntimeError(f"{relay_name} NIP-11 self did not match its disposable secret")
    websocket = WebSocket(relay, 2)
    websocket.close()


def main() -> int:
    verify("FAVA_E2E_INDEXER_URL", "FAVA_E2E_INDEXER_SECRET_KEY")
    verify("FAVA_E2E_FALLBACK_URL", "FAVA_E2E_FALLBACK_SECRET_KEY")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
