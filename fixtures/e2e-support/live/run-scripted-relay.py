#!/usr/bin/env python3
"""A relay that keeps the events it is given and misbehaves in one scripted way.

It stores every EVENT it receives (answering `OK true`, without checking the signature) and
answers a REQ from that store: the newest events each filter matches, up to the filter's limit,
then EOSE. It sends nothing to an open REQ afterwards. The mode decides how it misbehaves:

  closed    answers every REQ with CLOSED "rate-limited: slow down"
  reversed  sends the events oldest first (the limit still picks the newest ones)
  capped    returns at most --cap events per filter, whatever the limit asked
"""

import argparse
import asyncio
import base64
import hashlib
import json

WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
MAX_FRAME_BYTES = 1_048_576
CLOSED_MESSAGE = "rate-limited: slow down"


async def handshake(reader, writer):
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


async def fill(reader, buffer, size):
    while len(buffer) < size:
        chunk = await reader.read(65_536)
        if not chunk:
            return False
        buffer.extend(chunk)
    return True


async def receive_json(reader, writer, buffer):
    """The next text frame as JSON, or None when the peer closed or sent something unusable."""
    while True:
        if not await fill(reader, buffer, 2):
            return None
        opcode, masked, length = buffer[0] & 0x0F, bool(buffer[1] & 0x80), buffer[1] & 0x7F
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
        mask = bytes(buffer[offset:offset + 4]) if masked else b""
        offset += 4 if masked else 0
        payload = bytes(buffer[offset:offset + length])
        del buffer[:offset + length]
        if masked:
            payload = bytes(value ^ mask[index % 4] for index, value in enumerate(payload))
        if opcode == 8:
            return None
        if opcode == 9:
            if len(payload) > 125:
                return None
            writer.write(bytes([0x8A, len(payload)]) + payload)
            await writer.drain()
            continue
        if opcode != 1:
            continue
        try:
            return json.loads(payload.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            return None


async def send_json(writer, value):
    payload = json.dumps(value, separators=(",", ":")).encode("utf-8")
    if len(payload) < 126:
        header = bytes([0x81, len(payload)])
    elif len(payload) < 65_536:
        header = bytes([0x81, 126]) + len(payload).to_bytes(2, "big")
    else:
        header = bytes([0x81, 127]) + len(payload).to_bytes(8, "big")
    writer.write(header + payload)
    await writer.drain()


def matches(event, filter_):
    if "ids" in filter_ and event["id"] not in filter_["ids"]:
        return False
    if "authors" in filter_ and event["pubkey"] not in filter_["authors"]:
        return False
    if "kinds" in filter_ and event["kind"] not in filter_["kinds"]:
        return False
    if "since" in filter_ and event["created_at"] < filter_["since"]:
        return False
    if "until" in filter_ and event["created_at"] > filter_["until"]:
        return False
    return True


def answer(events, filters, mode, cap):
    """The events the REQ gets, in the order they are sent."""
    chosen = {}
    for filter_ in filters:
        found = sorted(
            (event for event in events.values() if matches(event, filter_)),
            key=lambda event: (-event["created_at"], event["id"]),
        )
        limit = filter_.get("limit")
        if limit is not None:
            found = found[:limit]
        if mode == "capped":
            found = found[:cap]
        chosen.update((event["id"], event) for event in found)
    ordered = sorted(chosen.values(), key=lambda event: (-event["created_at"], event["id"]))
    return list(reversed(ordered)) if mode == "reversed" else ordered


async def serve(mode, cap):
    events = {}

    async def handle(reader, writer):
        buffer = await handshake(reader, writer)
        if buffer is None:
            writer.close()
            return
        while True:
            frame = await receive_json(reader, writer, buffer)
            if not isinstance(frame, list) or not frame:
                break
            if frame[0] == "EVENT" and len(frame) >= 2 and isinstance(frame[1], dict):
                events[frame[1]["id"]] = frame[1]
                await send_json(writer, ["OK", frame[1]["id"], True, ""])
            elif frame[0] == "REQ" and len(frame) >= 2:
                subscription = frame[1]
                if mode == "closed":
                    await send_json(writer, ["CLOSED", subscription, CLOSED_MESSAGE])
                    continue
                for event in answer(events, frame[2:], mode, cap):
                    await send_json(writer, ["EVENT", subscription, event])
                await send_json(writer, ["EOSE", subscription])
        writer.close()

    server = await asyncio.start_server(handle, "127.0.0.1", 0)
    port = server.sockets[0].getsockname()[1]
    print(f"SCRIPTED_BOUND=ws://127.0.0.1:{port}", flush=True)
    async with server:
        await server.serve_forever()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["closed", "reversed", "capped"], required=True)
    parser.add_argument("--cap", type=int, default=2)
    args = parser.parse_args()
    asyncio.run(serve(args.mode, args.cap))


if __name__ == "__main__":
    main()
