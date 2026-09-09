#!/usr/bin/env python3
"""Bounded owned WebSocket relays for publication-progress fault scenarios."""

import argparse
import asyncio
import base64
import contextlib
import hashlib
import json
import os


WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
MAX_FRAME_BYTES = 131_072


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


async def receive_json(reader, buffer):
    while len(buffer) < 2:
        chunk = await reader.read(4_096)
        if not chunk:
            return None
        buffer.extend(chunk)
    first, second = buffer[0], buffer[1]
    opcode, masked, length = first & 0x0F, bool(second & 0x80), second & 0x7F
    header = 2 + (2 if length == 126 else 8 if length == 127 else 0) + (4 if masked else 0)
    while len(buffer) < header:
        chunk = await reader.read(4_096)
        if not chunk:
            return None
        buffer.extend(chunk)
    offset = 2
    if length == 126:
        length, offset = int.from_bytes(buffer[2:4], "big"), 4
    elif length == 127:
        length, offset = int.from_bytes(buffer[2:10], "big"), 10
    if length > MAX_FRAME_BYTES:
        return None
    mask = bytes(buffer[offset:offset + 4]) if masked else b""
    offset += 4 if masked else 0
    while len(buffer) < offset + length:
        chunk = await reader.read(4_096)
        if not chunk:
            return None
        buffer.extend(chunk)
    payload = bytes(buffer[offset:offset + length])
    del buffer[:offset + length]
    if masked:
        payload = bytes(value ^ mask[index % 4] for index, value in enumerate(payload))
    if opcode == 8:
        return None
    if opcode != 1:
        return await receive_json(reader, buffer)
    try:
        return json.loads(payload.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        return None


async def send_json(writer, value):
    payload = json.dumps(value, separators=(",", ":")).encode("utf-8")
    writer.write(bytes([0x81, len(payload)]) + payload)
    await writer.drain()


async def event_frame(reader, buffer):
    while True:
        frame = await receive_json(reader, buffer)
        if not isinstance(frame, list) or len(frame) < 2:
            return None
        if frame[0] == "EVENT" and isinstance(frame[1], dict):
            event_id = frame[1].get("id")
            if isinstance(event_id, str) and len(event_id) == 64:
                return event_id
            return None


async def serve(mode, ready_fd, silence_receipt_socket):
    ready = asyncio.Event()
    loop = asyncio.get_running_loop()
    silence_event = asyncio.Event()
    silence_event_id = None
    if ready_fd is not None:
        os.set_blocking(ready_fd, False)

        def readable():
            try:
                data = os.read(ready_fd, 4_096)
            except BlockingIOError:
                return
            if data:
                ready.set()
            loop.remove_reader(ready_fd)
            os.close(ready_fd)

        loop.add_reader(ready_fd, readable)
    else:
        ready.set()

    async def receipt_handle(reader, writer):
        await silence_event.wait()
        writer.write((silence_event_id + "\n").encode("ascii"))
        await writer.drain()
        writer.close()

    receipt_server = None
    if mode == "silence":
        if silence_receipt_socket is None:
            raise RuntimeError("silence relay requires its owned receipt socket")
        receipt_server = await asyncio.start_unix_server(receipt_handle, silence_receipt_socket)

    async def handle(reader, writer):
        nonlocal silence_event_id
        buffer = await handshake(reader, writer)
        if buffer is None:
            writer.close()
            return
        event_id = await event_frame(reader, buffer)
        if event_id is None:
            writer.close()
            return
        if mode == "refuse":
            await send_json(writer, ["OK", event_id, False, "refused by owned fixture"])
            await reader.read()
        elif mode == "silence":
            if silence_event_id is not None:
                raise RuntimeError("silence relay received more than one event")
            silence_event_id = event_id
            silence_event.set()
            await reader.read()
        else:
            # The app marker and this wire EVENT may arrive in either order;
            # never close on either fact alone.
            await ready.wait()
        writer.write(b"\x88\x00")
        await writer.drain()
        writer.close()
        await writer.wait_closed()

    server = await asyncio.start_server(handle, "127.0.0.1", 0)
    port = server.sockets[0].getsockname()[1]
    print(f"PUBLICATION_BOUND=ws://127.0.0.1:{port}", flush=True)
    try:
        async with server:
            if receipt_server is None:
                await server.serve_forever()
            async with receipt_server:
                await server.serve_forever()
    finally:
        if ready_fd is not None:
            with contextlib.suppress(ValueError):
                loop.remove_reader(ready_fd)
            with contextlib.suppress(OSError):
                os.close(ready_fd)
        if silence_receipt_socket is not None:
            with contextlib.suppress(FileNotFoundError):
                os.unlink(silence_receipt_socket)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["refuse", "silence", "store-barrier"], required=True)
    parser.add_argument("--silence-receipt-socket")
    args = parser.parse_args()
    ready_fd = os.environ.get("FAVA_E2E_STORE_READY_FD") if args.mode == "store-barrier" else None
    if args.mode == "silence" and not args.silence_receipt_socket:
        raise SystemExit("silence requires --silence-receipt-socket")
    asyncio.run(
        serve(
            args.mode,
            int(ready_fd) if ready_fd else None,
            args.silence_receipt_socket,
        )
    )


if __name__ == "__main__":
    main()
