#!/usr/bin/env python3
"""Disposable loopback NIP-42 scripted WebSocket relay fixture for fava-repl and E2E tests.

Supports foreground mode (prints ``AUTH_RELAY_BOUND=ws://127.0.0.1:<port>``) and
detached TTL-owned daemon mode (``--start --ttl <seconds>``, printing JSON
``{"address": "ws://127.0.0.1:<port>", "pid": <pid>}``).

Modes:
  require-read       accepts EVENT writes; rejects unauthenticated REQ with AUTH +
                     CLOSED "auth-required: login to read"; serves stored & live events after AUTH.
  partial-proactive  accepts EVENT writes; events tagged ["visibility", "private"] are private;
                     unauthenticated REQ receives public events + EOSE + proactive AUTH + NOTICE;
                     authenticated REQ receives public + private stored & live events.
  require-write      allows unauthenticated REQ (and fans out accepted events across all connections);
                     rejects unauthenticated EVENT with AUTH + OK false "auth-required: login to publish";
                     accepts and fans out EVENT writes after AUTH.
  reject-auth        rejects unauthenticated REQ and EVENT with AUTH + auth-required;
                     always rejects AUTH with OK false "restricted: not allowed".
"""

import argparse
import asyncio
import base64
import contextlib
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import signal
import subprocess
import sys

WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
MAX_FRAME_BYTES = 1_048_576
HEX64 = re.compile(r"^[0-9a-fA-F]{64}$")
HEX128 = re.compile(r"^[0-9a-fA-F]{128}$")

MODES = ("require-read", "partial-proactive", "require-write", "reject-auth")


def encode_frame(opcode: int, payload: bytes) -> bytes:
    first = 0x80 | (opcode & 0x0F)
    length = len(payload)
    if length < 126:
        header = bytes([first, length])
    elif length < 65_536:
        header = bytes([first, 126]) + length.to_bytes(2, "big")
    else:
        header = bytes([first, 127]) + length.to_bytes(8, "big")
    return header + payload


async def handshake(reader: asyncio.StreamReader, writer: asyncio.StreamWriter):
    request = bytearray()
    while b"\r\n\r\n" not in request and len(request) <= 16_384:
        chunk = await reader.read(4_096)
        if not chunk:
            return None
        request.extend(chunk)
    if b"\r\n\r\n" not in request:
        return None
    head, _, remaining = bytes(request).partition(b"\r\n\r\n")
    headers = {}
    for line in head.decode("ascii", "replace").split("\r\n")[1:]:
        name, separator, value = line.partition(":")
        if separator:
            headers[name.strip().lower()] = value.strip()
    key = headers.get("sec-websocket-key")
    if not key:
        return None
    accept = base64.b64encode(
        hashlib.sha1((key + WEBSOCKET_GUID).encode("ascii")).digest()
    ).decode("ascii")
    writer.write(
        (
            "HTTP/1.1 101 Switching Protocols\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Accept: {accept}\r\n\r\n"
        ).encode("ascii")
    )
    await writer.drain()
    return bytearray(remaining)


async def fill(reader: asyncio.StreamReader, buffer: bytearray, size: int) -> bool:
    while len(buffer) < size:
        try:
            chunk = await reader.read(65_536)
        except (ConnectionError, OSError):
            return False
        if not chunk:
            return False
        buffer.extend(chunk)
    return True


class Connection:
    def __init__(self, writer: asyncio.StreamWriter):
        self.writer = writer
        self.write_lock = asyncio.Lock()
        self.challenge = secrets.token_hex(16)
        self.challenge_sent = False
        self.authed_pubkey = None
        self.subscriptions = {}
        self.closed = False

    async def send_frame(self, opcode: int, payload: bytes) -> bool:
        if self.closed or self.writer.is_closing():
            return False
        data = encode_frame(opcode, payload)
        async with self.write_lock:
            if self.closed or self.writer.is_closing():
                return False
            try:
                self.writer.write(data)
                await self.writer.drain()
                return True
            except (ConnectionError, OSError):
                self.closed = True
                return False

    async def send_json(self, value) -> bool:
        payload = json.dumps(value, separators=(",", ":")).encode("utf-8")
        return await self.send_frame(0x1, payload)

    async def ensure_challenge(self) -> bool:
        if not self.challenge_sent:
            self.challenge_sent = True
            return await self.send_json(["AUTH", self.challenge])
        return True

    def close(self):
        self.closed = True
        with contextlib.suppress(Exception):
            self.writer.close()


async def receive_json(reader: asyncio.StreamReader, buffer: bytearray, conn: Connection):
    """Return the next decoded JSON text message, or None on close or protocol error."""
    fragments = None
    total_bytes = 0
    while True:
        if not await fill(reader, buffer, 2):
            return None
        first, second = buffer[0], buffer[1]
        fin = bool(first & 0x80)
        opcode = first & 0x0F
        masked = bool(second & 0x80)
        length = second & 0x7F
        offset = 2
        if length == 126:
            if not await fill(reader, buffer, 4):
                return None
            length, offset = int.from_bytes(buffer[2:4], "big"), 4
        elif length == 127:
            if not await fill(reader, buffer, 10):
                return None
            length, offset = int.from_bytes(buffer[2:10], "big"), 10
        if length > MAX_FRAME_BYTES:
            return None
        if not await fill(reader, buffer, offset + (4 if masked else 0) + length):
            return None
        mask = bytes(buffer[offset : offset + 4]) if masked else b""
        offset += 4 if masked else 0
        payload = bytes(buffer[offset : offset + length])
        del buffer[: offset + length]
        if masked:
            payload = bytes(
                value ^ mask[index % 4] for index, value in enumerate(payload)
            )

        if opcode == 8:
            await conn.send_frame(0x8, b"")
            return None
        if opcode == 9:
            await conn.send_frame(0xA, payload)
            continue
        if opcode == 10:
            continue

        if opcode == 1:
            if fin:
                try:
                    return json.loads(payload.decode("utf-8"))
                except (UnicodeDecodeError, json.JSONDecodeError):
                    return None
            fragments = [payload]
            total_bytes = len(payload)
        elif opcode == 0 and fragments is not None:
            total_bytes += len(payload)
            if total_bytes > MAX_FRAME_BYTES:
                return None
            fragments.append(payload)
            if fin:
                assembled = b"".join(fragments)
                fragments = None
                total_bytes = 0
                try:
                    return json.loads(assembled.decode("utf-8"))
                except (UnicodeDecodeError, json.JSONDecodeError):
                    return None
        else:
            fragments = None
            total_bytes = 0


def is_private(event: dict) -> bool:
    tags = event.get("tags")
    if not isinstance(tags, list):
        return False
    for tag in tags:
        if (
            isinstance(tag, list)
            and len(tag) >= 2
            and tag[0] == "visibility"
            and tag[1] == "private"
        ):
            return True
    return False


def can_see_event(mode: str, conn: Connection, event: dict) -> bool:
    if mode == "partial-proactive" and conn.authed_pubkey is None:
        return not is_private(event)
    if mode in ("require-read", "reject-auth") and conn.authed_pubkey is None:
        return False
    return True


def matches_filter(event: dict, flt: dict) -> bool:
    if not isinstance(flt, dict):
        return False
    if "ids" in flt:
        ids = flt["ids"]
        if not isinstance(ids, list) or event.get("id") not in ids:
            return False
    if "authors" in flt:
        authors = flt["authors"]
        if not isinstance(authors, list) or event.get("pubkey") not in authors:
            return False
    if "kinds" in flt:
        kinds = flt["kinds"]
        if not isinstance(kinds, list) or event.get("kind") not in kinds:
            return False
    created_at = event.get("created_at", 0)
    if "since" in flt and created_at < flt["since"]:
        return False
    if "until" in flt and created_at > flt["until"]:
        return False

    tags = event.get("tags")
    for key, wanted in flt.items():
        if len(key) == 2 and key[0] == "#" and key[1].isascii() and key[1].isalpha():
            if not isinstance(wanted, list):
                return False
            wanted_set = set(wanted)
            tag_name = key[1]
            if not isinstance(tags, list) or not any(
                isinstance(tag, list)
                and len(tag) >= 2
                and tag[0] == tag_name
                and tag[1] in wanted_set
                for tag in tags
            ):
                return False
    return True


def query_events(events: dict, filters: list, predicate) -> list:
    chosen = {}
    for flt in filters:
        if not isinstance(flt, dict):
            continue
        found = sorted(
            (
                event
                for event in events.values()
                if predicate(event) and matches_filter(event, flt)
            ),
            key=lambda event: (-event.get("created_at", 0), event.get("id", "")),
        )
        limit = flt.get("limit")
        if isinstance(limit, int) and limit >= 0:
            found = found[:limit]
        for event in found:
            chosen[event["id"]] = event
    return sorted(
        chosen.values(),
        key=lambda event: (-event.get("created_at", 0), event.get("id", "")),
    )


def normalize_relay_url(url: str) -> str:
    return url.strip().rstrip("/").lower()


def validate_auth_event(event, expected_challenge: str, relay_url: str):
    if not isinstance(event, dict):
        return None, "auth event must be a JSON object"
    if event.get("kind") != 22242:
        return None, "auth event kind must be 22242"

    event_id = event.get("id")
    pubkey = event.get("pubkey")
    sig = event.get("sig")
    if not isinstance(event_id, str) or not HEX64.match(event_id):
        return None, "auth event has invalid id"
    if not isinstance(pubkey, str) or not HEX64.match(pubkey):
        return None, "auth event has invalid pubkey"
    if not isinstance(sig, str) or not HEX128.match(sig):
        return None, "auth event has invalid sig"

    tags = event.get("tags")
    if not isinstance(tags, list):
        return None, "auth event tags must be a list"

    challenges = []
    relays = []
    for tag in tags:
        if not isinstance(tag, list) or len(tag) < 2:
            continue
        key, val = tag[0], tag[1]
        if not isinstance(key, str) or not isinstance(val, str):
            continue
        if key == "challenge":
            challenges.append(val)
        elif key == "relay":
            relays.append(val)

    if expected_challenge not in challenges:
        return None, "auth event challenge tag mismatch"

    expected_relay = normalize_relay_url(relay_url)
    if not any(normalize_relay_url(val) == expected_relay for val in relays):
        return None, "auth event relay tag mismatch"

    return pubkey.lower(), None


async def serve_async(args) -> int:
    mode = args.mode
    events = {}
    connections = set()
    relay_url_box = [""]

    async def fan_out(event: dict):
        for peer in list(connections):
            if peer.closed:
                continue
            if not can_see_event(mode, peer, event):
                continue
            for sub_id, filters in list(peer.subscriptions.items()):
                if any(matches_filter(event, flt) for flt in filters):
                    await peer.send_json(["EVENT", sub_id, event])

    async def store_and_broadcast(conn: Connection, event: dict):
        event_id = event.get("id")
        if not isinstance(event_id, str):
            await conn.send_json(["OK", "", False, "invalid: missing event id"])
            return
        is_new = event_id not in events
        events[event_id] = event
        await conn.send_json(["OK", event_id, True, ""])
        if is_new:
            await fan_out(event)

    async def handle(reader: asyncio.StreamReader, writer: asyncio.StreamWriter):
        buffer = await handshake(reader, writer)
        if buffer is None:
            writer.close()
            return
        conn = Connection(writer)
        connections.add(conn)
        try:
            while True:
                frame = await receive_json(reader, buffer, conn)
                if not isinstance(frame, list) or not frame:
                    break
                verb = frame[0]

                if verb == "AUTH" and len(frame) >= 2:
                    auth_event = frame[1]
                    event_id = (
                        auth_event.get("id")
                        if isinstance(auth_event, dict)
                        and isinstance(auth_event.get("id"), str)
                        else ""
                    )
                    if mode == "reject-auth":
                        await conn.send_json(
                            ["OK", event_id, False, "restricted: not allowed"]
                        )
                        continue
                    pubkey, err = validate_auth_event(
                        auth_event, conn.challenge, relay_url_box[0]
                    )
                    if err is not None:
                        await conn.send_json(["OK", event_id, False, f"invalid: {err}"])
                        continue
                    conn.authed_pubkey = pubkey
                    await conn.send_json(["OK", event_id, True, ""])

                elif verb == "EVENT" and len(frame) >= 2 and isinstance(frame[1], dict):
                    event = frame[1]
                    event_id = event.get("id") if isinstance(event.get("id"), str) else ""
                    if mode == "require-write" and conn.authed_pubkey is None:
                        await conn.ensure_challenge()
                        await conn.send_json(
                            ["OK", event_id, False, "auth-required: login to publish"]
                        )
                        continue
                    if mode == "reject-auth" and conn.authed_pubkey is None:
                        await conn.ensure_challenge()
                        await conn.send_json(
                            ["OK", event_id, False, "auth-required: auth required"]
                        )
                        continue
                    await store_and_broadcast(conn, event)

                elif verb == "REQ" and len(frame) >= 2 and isinstance(frame[1], str):
                    sub_id = frame[1]
                    filters = [flt for flt in frame[2:] if isinstance(flt, dict)]
                    if mode == "require-read" and conn.authed_pubkey is None:
                        await conn.ensure_challenge()
                        await conn.send_json(
                            ["CLOSED", sub_id, "auth-required: login to read"]
                        )
                        continue
                    if mode == "reject-auth" and conn.authed_pubkey is None:
                        await conn.ensure_challenge()
                        await conn.send_json(
                            ["CLOSED", sub_id, "auth-required: auth required"]
                        )
                        continue

                    conn.subscriptions[sub_id] = filters
                    visible = lambda ev: can_see_event(mode, conn, ev)
                    for event in query_events(events, filters, visible):
                        await conn.send_json(["EVENT", sub_id, event])
                    await conn.send_json(["EOSE", sub_id])
                    if mode == "partial-proactive" and conn.authed_pubkey is None:
                        await conn.ensure_challenge()
                        await conn.send_json(
                            ["NOTICE", "authenticate to see private events"]
                        )

                elif verb == "CLOSE" and len(frame) >= 2 and isinstance(frame[1], str):
                    conn.subscriptions.pop(frame[1], None)
        finally:
            connections.discard(conn)
            conn.close()
            with contextlib.suppress(Exception):
                await writer.wait_closed()

    server = await asyncio.start_server(handle, "127.0.0.1", 0)
    port = server.sockets[0].getsockname()[1]
    relay_url = f"ws://127.0.0.1:{port}"
    relay_url_box[0] = relay_url

    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        with contextlib.suppress(NotImplementedError):
            loop.add_signal_handler(sig, stop.set)

    if args.serve:
        print(json.dumps({"address": relay_url, "pid": os.getpid()}), flush=True)
    else:
        print(f"AUTH_RELAY_BOUND={relay_url}", flush=True)

    if args.detach_stdio:
        with open(os.devnull, "rb") as devnull_in, open(os.devnull, "wb") as devnull_out:
            os.dup2(devnull_in.fileno(), 0)
            os.dup2(devnull_out.fileno(), 1)
            os.dup2(devnull_out.fileno(), 2)

    try:
        if args.ttl is not None and args.ttl > 0:
            with contextlib.suppress(asyncio.TimeoutError):
                await asyncio.wait_for(stop.wait(), timeout=args.ttl)
        else:
            await stop.wait()
    finally:
        server.close()
        for peer in list(connections):
            peer.close()
        with contextlib.suppress(asyncio.TimeoutError):
            await asyncio.wait_for(server.wait_closed(), timeout=1.0)
    return 0


def start_detached(args) -> int:
    ttl = args.ttl if args.ttl is not None else 180.0
    cmd = [
        sys.executable,
        "-u",
        str(Path(__file__).resolve()),
        "--serve",
        "--detach-stdio",
        "--mode",
        args.mode,
        "--ttl",
        str(ttl),
    ]
    owner = subprocess.Popen(
        cmd,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        start_new_session=True,
        text=True,
    )
    with owner.stdout:
        ready = owner.stdout.readline()
    if not ready:
        return owner.wait() or 1
    print(ready, end="", flush=True)
    return 0


def parse_arguments():
    parser = argparse.ArgumentParser(
        description="Disposable loopback NIP-42 scripted WebSocket relay fixture."
    )
    parser.add_argument(
        "--mode",
        choices=MODES,
        required=True,
        help="NIP-42 relay behavior mode",
    )
    lifecycle = parser.add_mutually_exclusive_group()
    lifecycle.add_argument(
        "--start",
        action="store_true",
        help="return ready JSON for one detached, TTL-owned NIP-42 relay",
    )
    lifecycle.add_argument("--serve", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument(
        "--detach-stdio", action="store_true", help=argparse.SUPPRESS
    )
    parser.add_argument(
        "--ttl",
        type=float,
        default=None,
        help="absolute lifetime in seconds (default: 180 for --start, unlimited in foreground)",
    )
    return parser.parse_args()


if __name__ == "__main__":
    arguments = parse_arguments()
    if arguments.start:
        raise SystemExit(start_detached(arguments))
    raise SystemExit(asyncio.run(serve_async(arguments)))
