#!/usr/bin/env python3
"""Disposable loopback WebSocket liveness relay fixture for fava-repl and E2E tests.

Supports foreground mode (prints ``LIVENESS_RELAY_BOUND=ws://127.0.0.1:<port>``) and
detached TTL-owned daemon mode (``--start --ttl <seconds>``, printing JSON
``{"address": "ws://127.0.0.1:<port>", "pid": <pid>, "state_file": "<path>"}``).

Modes:
  responsive         ordinary loopback Nostr relay that answers WebSocket Ping (0x9)
                     with Pong (0xA) and serves stored/live EVENTs and EOSE.
  silent-first-req   answers the first REQing socket with stored EVENTs + EOSE, then
                     puts that socket into silent mode (keeps TCP open, drops all
                     subsequent frames including Ping without sending Pong/Close/EVENT).
                     Other connections (e.g. a separate publisher or the client's
                     reconnected socket #2) behave normally and answer Ping with Pong.
  blackhole-dial     accepts TCP connections and never writes an HTTP 101 WebSocket
                     upgrade response, exercising CONNECT_DEADLINE (20 s).
"""

import argparse
import asyncio
import base64
import contextlib
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile

WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
MAX_FRAME_BYTES = 1_048_576

MODES = ("responsive", "silent-first-req", "blackhole-dial")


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


class StateTracker:
    def __init__(self, mode: str, state_path: Path):
        self.path = state_path
        self.data = {
            "events_stored": 0,
            "mode": mode,
            "pings_received": 0,
            "pongs_sent": 0,
            "req_connections": 0,
            "reqs_received": 0,
            "silenced_sockets": 0,
            "tcp_accepts": 0,
            "ws_connections": 0,
        }
        self.flush()

    def increment(self, key: str, delta: int = 1) -> None:
        self.data[key] += delta
        self.flush()

    def set_value(self, key: str, value: int) -> None:
        self.data[key] = value
        self.flush()

    def flush(self) -> None:
        tmp = self.path.with_suffix(self.path.suffix + ".tmp")
        encoded = json.dumps(self.data, sort_keys=True, separators=(",", ":"))
        tmp.write_text(encoded + "\n", encoding="utf-8")
        os.replace(tmp, self.path)


class Connection:
    def __init__(self, writer: asyncio.StreamWriter):
        self.writer = writer
        self.write_lock = asyncio.Lock()
        self.subscriptions = {}
        self.sent_req = False
        self.silent = False
        self.closed = False

    async def send_frame(self, opcode: int, payload: bytes) -> bool:
        if self.closed or self.silent or self.writer.is_closing():
            return False
        data = encode_frame(opcode, payload)
        async with self.write_lock:
            if self.closed or self.silent or self.writer.is_closing():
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

    def close(self) -> None:
        self.closed = True
        with contextlib.suppress(Exception):
            self.writer.close()


async def receive_json(
    reader: asyncio.StreamReader,
    buffer: bytearray,
    conn: Connection,
    tracker: StateTracker,
):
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
            if not conn.silent:
                await conn.send_frame(0x8, b"")
            return None
        if opcode == 9:
            tracker.increment("pings_received")
            if not conn.silent:
                if await conn.send_frame(0xA, payload):
                    tracker.increment("pongs_sent")
            continue
        if opcode == 10:
            continue

        if conn.silent:
            # Drop all client frames on a silent socket without writing anything back.
            fragments = None
            total_bytes = 0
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


def query_events(events: dict, filters: list) -> list:
    chosen = {}
    for flt in filters:
        if not isinstance(flt, dict):
            continue
        found = sorted(
            (event for event in events.values() if matches_filter(event, flt)),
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


async def serve_async(args) -> int:
    mode = args.mode
    events = {}
    connections = set()
    blackhole_writers = set()
    first_req_silenced = [False]

    owned_dir = None
    if args.state_file:
        state_path = Path(args.state_file)
        state_path.parent.mkdir(parents=True, exist_ok=True)
    else:
        owned_dir = Path(tempfile.mkdtemp(prefix="fava-liveness-relay-"))
        state_path = owned_dir / "state.json"

    tracker = StateTracker(mode, state_path)
    stop = asyncio.Event()

    async def fan_out(event: dict):
        for peer in list(connections):
            if peer.closed or peer.silent:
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
        tracker.set_value("events_stored", len(events))
        await conn.send_json(["OK", event_id, True, ""])
        if is_new:
            await fan_out(event)

    async def handle_blackhole(
        reader: asyncio.StreamReader, writer: asyncio.StreamWriter
    ):
        tracker.increment("tcp_accepts")
        blackhole_writers.add(writer)
        try:
            # Drain client HTTP upgrade bytes without ever answering or closing the socket.
            while not stop.is_set():
                read_task = asyncio.create_task(reader.read(4_096))
                stop_task = asyncio.create_task(stop.wait())
                done, pending = await asyncio.wait(
                    {read_task, stop_task}, return_when=asyncio.FIRST_COMPLETED
                )
                for task in pending:
                    task.cancel()
                if stop_task in done:
                    break
                try:
                    chunk = read_task.result()
                except (ConnectionError, OSError):
                    break
                if not chunk:
                    break
        finally:
            blackhole_writers.discard(writer)
            with contextlib.suppress(Exception):
                writer.close()
                await writer.wait_closed()

    async def handle_websocket(
        reader: asyncio.StreamReader, writer: asyncio.StreamWriter
    ):
        tracker.increment("tcp_accepts")
        buffer = await handshake(reader, writer)
        if buffer is None:
            writer.close()
            return
        tracker.increment("ws_connections")
        conn = Connection(writer)
        connections.add(conn)
        try:
            while True:
                frame = await receive_json(reader, buffer, conn, tracker)
                if not isinstance(frame, list) or not frame:
                    break
                verb = frame[0]

                if verb == "EVENT" and len(frame) >= 2 and isinstance(frame[1], dict):
                    await store_and_broadcast(conn, frame[1])

                elif verb == "REQ" and len(frame) >= 2 and isinstance(frame[1], str):
                    sub_id = frame[1]
                    filters = [flt for flt in frame[2:] if isinstance(flt, dict)]
                    if not conn.sent_req:
                        conn.sent_req = True
                        tracker.increment("req_connections")
                    tracker.increment("reqs_received")
                    conn.subscriptions[sub_id] = filters
                    for event in query_events(events, filters):
                        await conn.send_json(["EVENT", sub_id, event])
                    await conn.send_json(["EOSE", sub_id])
                    if mode == "silent-first-req" and not first_req_silenced[0]:
                        first_req_silenced[0] = True
                        conn.silent = True
                        tracker.increment("silenced_sockets")

                elif verb == "CLOSE" and len(frame) >= 2 and isinstance(frame[1], str):
                    conn.subscriptions.pop(frame[1], None)
        finally:
            connections.discard(conn)
            conn.close()
            with contextlib.suppress(Exception):
                await writer.wait_closed()

    handler = handle_blackhole if mode == "blackhole-dial" else handle_websocket
    server = await asyncio.start_server(handler, "127.0.0.1", 0)
    port = server.sockets[0].getsockname()[1]
    relay_url = f"ws://127.0.0.1:{port}"

    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        with contextlib.suppress(NotImplementedError):
            loop.add_signal_handler(sig, stop.set)

    if args.serve:
        print(
            json.dumps(
                {
                    "address": relay_url,
                    "pid": os.getpid(),
                    "state_file": str(state_path),
                }
            ),
            flush=True,
        )
    else:
        print(f"LIVENESS_RELAY_BOUND={relay_url}", flush=True)
        print(f"LIVENESS_RELAY_STATE={state_path}", flush=True)

    if args.detach_stdio:
        with open(os.devnull, "rb") as devnull_in, open(
            os.devnull, "wb"
        ) as devnull_out:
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
        stop.set()
        server.close()
        for peer in list(connections):
            peer.close()
        for writer in list(blackhole_writers):
            with contextlib.suppress(Exception):
                writer.close()
        with contextlib.suppress(asyncio.TimeoutError):
            await asyncio.wait_for(server.wait_closed(), timeout=1.0)
        if owned_dir is not None:
            shutil.rmtree(owned_dir, ignore_errors=True)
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
    if args.state_file:
        cmd.extend(["--state-file", args.state_file])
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
        description="Disposable loopback WebSocket liveness relay fixture."
    )
    parser.add_argument(
        "--mode",
        choices=MODES,
        required=True,
        help="liveness relay behavior mode",
    )
    lifecycle = parser.add_mutually_exclusive_group()
    lifecycle.add_argument(
        "--start",
        action="store_true",
        help="return ready JSON for one detached, TTL-owned liveness relay",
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
    parser.add_argument(
        "--state-file",
        default=None,
        help="optional path for the JSON counter snapshot file",
    )
    return parser.parse_args()


if __name__ == "__main__":
    arguments = parse_arguments()
    if arguments.start:
        raise SystemExit(start_detached(arguments))
    raise SystemExit(asyncio.run(serve_async(arguments)))
