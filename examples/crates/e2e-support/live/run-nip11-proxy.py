#!/usr/bin/env python3
"""Serve one owned NIP-11 `self` document and proxy WebSockets to a relay."""

import argparse
import asyncio
import json


MAX_HEADERS = 16_384


async def copy(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
    try:
        while data := await reader.read(16_384):
            writer.write(data)
            await writer.drain()
    finally:
        writer.close()


async def serve(host: str, port: int, upstream_host: str, upstream_port: int, pubkey: str, control: str | None, initial_self: bool) -> None:
    state = {"self_enabled": initial_self}
    async def handle(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        try:
            request = await reader.readuntil(b"\r\n\r\n")
            if len(request) > MAX_HEADERS:
                return
            head = request.decode("ascii", "replace")
            first = head.split("\r\n", 1)[0]
            if "upgrade: websocket" not in head.lower():
                document = {"name": "fava2-e2e"}
                if state["self_enabled"]:
                    document["self"] = pubkey
                body = json.dumps(document).encode("utf-8")
                writer.write(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/nostr+json\r\n"
                    + f"Content-Length: {len(body)}\r\nConnection: close\r\n\r\n".encode("ascii")
                    + body
                )
                await writer.drain()
                return
            if not first.startswith("GET "):
                return
            upstream_reader, upstream_writer = await asyncio.open_connection(upstream_host, upstream_port)
            upstream_writer.write(request)
            await upstream_writer.drain()
            await asyncio.gather(copy(reader, upstream_writer), copy(upstream_reader, writer))
        except (asyncio.IncompleteReadError, ConnectionError, OSError):
            return
        finally:
            writer.close()

    async def control_handle(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        try:
            command = await reader.readline()
            if command == b"enable-self\n":
                state["self_enabled"] = True
                writer.write(b"self-enabled\n")
            else:
                writer.write(b"invalid-command\n")
            await writer.drain()
        finally:
            writer.close()

    server = await asyncio.start_server(handle, host, port)
    control_server = await asyncio.start_unix_server(control_handle, control) if control else None
    bound = server.sockets[0].getsockname()[1]
    print(f"NIP11_BOUND=ws://{host}:{bound}", flush=True)
    async with server:
        if control_server:
            async with control_server:
                await server.serve_forever()
        else:
            await server.serve_forever()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--upstream-host", default="127.0.0.1")
    parser.add_argument("--upstream-port", type=int, required=True)
    parser.add_argument("--pubkey", required=True)
    parser.add_argument("--control-socket")
    parser.add_argument("--initial-self", action="store_true")
    args = parser.parse_args()
    asyncio.run(serve("127.0.0.1", args.port, args.upstream_host, args.upstream_port, args.pubkey, args.control_socket, args.initial_self))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
