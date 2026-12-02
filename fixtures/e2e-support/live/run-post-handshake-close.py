#!/usr/bin/env python3
"""Owned loopback endpoint that closes after one real WebSocket EVENT, without OK."""

import base64
import hashlib
import json
import socket
import sys


WEBSOCKET_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
MAX_HANDSHAKE_BYTES = 16_384
MAX_FRAME_BYTES = 131_072


def read_more(connection: socket.socket, buffer: bytearray, size: int) -> bool:
    while len(buffer) < size:
        chunk = connection.recv(4_096)
        if not chunk:
            return False
        buffer.extend(chunk)
    return True


def receive_event(connection: socket.socket, buffer: bytearray) -> bool:
    """Require a masked textual Nostr EVENT frame before the intentional close."""
    while True:
        if not read_more(connection, buffer, 2):
            return False
        first, second = buffer[0], buffer[1]
        opcode, masked, length = first & 0x0F, bool(second & 0x80), second & 0x7F
        header = 2 + (2 if length == 126 else 8 if length == 127 else 0) + (4 if masked else 0)
        if not read_more(connection, buffer, header):
            return False
        offset = 2
        if length == 126:
            length, offset = int.from_bytes(buffer[2:4], "big"), 4
        elif length == 127:
            length, offset = int.from_bytes(buffer[2:10], "big"), 10
        if length > MAX_FRAME_BYTES or not masked or not read_more(connection, buffer, header + length):
            return False
        mask = bytes(buffer[offset : offset + 4])
        payload = bytes(
            value ^ mask[index % 4]
            for index, value in enumerate(buffer[header : header + length])
        )
        del buffer[: header + length]
        if opcode == 8:
            return False
        if opcode == 9:
            connection.sendall(bytes([0x8A, len(payload)]) + payload)
            continue
        if opcode != 1:
            continue
        try:
            frame = json.loads(payload.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            return False
        return (
            isinstance(frame, list)
            and len(frame) >= 2
            and frame[0] == "EVENT"
            and isinstance(frame[1], dict)
            and isinstance(frame[1].get("id"), str)
            and len(frame[1]["id"]) == 64
        )


def close_after_event(connection: socket.socket) -> None:
    connection.settimeout(2)
    request = bytearray()
    try:
        while b"\r\n\r\n" not in request and len(request) < MAX_HANDSHAKE_BYTES:
            chunk = connection.recv(4_096)
            if not chunk:
                return
            request.extend(chunk)
        if b"\r\n\r\n" not in request:
            return
        headers = {}
        head, _, remaining = bytes(request).partition(b"\r\n\r\n")
        for line in head.decode("ascii", "replace").split("\r\n")[1:]:
            name, separator, value = line.partition(":")
            if separator:
                headers[name.strip().lower()] = value.strip()
        key = headers.get("sec-websocket-key")
        if not key:
            return
        accepted = base64.b64encode(
            hashlib.sha1((key + WEBSOCKET_GUID).encode("ascii")).digest()
        ).decode("ascii")
        connection.sendall(
            (
                "HTTP/1.1 101 Switching Protocols\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                f"Sec-WebSocket-Accept: {accepted}\r\n\r\n"
            ).encode("ascii")
        )
        # This is intentionally the only terminal action: it follows a real
        # EVENT and sends neither an OK acknowledgement nor an HTTP refusal.
        if receive_event(connection, bytearray(remaining)):
            connection.sendall(b"\x88\x00")
    except OSError:
        # A peer can leave before the post-upgrade write; no endpoint success is
        # inferred from that connection.
        pass


if len(sys.argv) != 2:
    raise SystemExit("usage: run-post-handshake-close.py PORT")

port = int(sys.argv[1])
with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", port))
    listener.listen()
    bound_port = listener.getsockname()[1]
    print(f"POST_HANDSHAKE_CLOSE_BOUND=ws://127.0.0.1:{bound_port}", flush=True)
    while True:
        connection, _ = listener.accept()
        with connection:
            close_after_event(connection)
