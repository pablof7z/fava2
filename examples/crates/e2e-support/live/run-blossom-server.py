#!/usr/bin/env python3
"""Disposable loopback Blossom (BUD-01/BUD-02) server fixture for fava-repl and E2E tests."""

import argparse
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import threading
import time
from urllib.parse import parse_qs, urlsplit

HEX64 = re.compile(r"^[0-9a-fA-F]{64}$")
HEX128 = re.compile(r"^[0-9a-fA-F]{128}$")

MIME_EXTENSIONS = {
    "text/plain": "txt",
    "text/markdown": "md",
    "application/json": "json",
    "image/png": "png",
    "image/jpeg": "jpg",
    "image/webp": "webp",
    "image/gif": "gif",
}


class BlossomStore:
    def __init__(self):
        self._lock = threading.Lock()
        # sha256 -> {"data": bytes, "mime_type": str | None, "uploaded": int, "owners": set[str]}
        self._blobs = {}

    def put(self, sha256: str, data: bytes, mime_type, owner: str, uploaded: int):
        with self._lock:
            existing = self._blobs.get(sha256)
            if existing is not None:
                existing["owners"].add(owner)
                if mime_type and not existing["mime_type"]:
                    existing["mime_type"] = mime_type
                return existing["mime_type"], existing["uploaded"]
            self._blobs[sha256] = {
                "data": data,
                "mime_type": mime_type,
                "uploaded": uploaded,
                "owners": {owner},
            }
            return mime_type, uploaded

    def get(self, sha256: str):
        with self._lock:
            entry = self._blobs.get(sha256)
            if entry is None:
                return None
            return entry["data"], entry["mime_type"]

    def list_for(self, pubkey: str, since=None, until=None):
        with self._lock:
            results = []
            for sha256, entry in self._blobs.items():
                if pubkey not in entry["owners"]:
                    continue
                uploaded = entry["uploaded"]
                if since is not None and uploaded < since:
                    continue
                if until is not None and uploaded > until:
                    continue
                results.append(
                    (
                        sha256,
                        len(entry["data"]),
                        entry["mime_type"],
                        uploaded,
                    )
                )
        results.sort(key=lambda item: (-item[3], item[0]))
        return results

    def delete(self, sha256: str, requester: str):
        with self._lock:
            entry = self._blobs.get(sha256)
            if entry is None:
                return "not_found"
            if requester not in entry["owners"]:
                return "forbidden"
            entry["owners"].discard(requester)
            if not entry["owners"]:
                del self._blobs[sha256]
            return "deleted"


def parse_auth_header(header_value, expected_verb: str, expected_sha256=None):
    if not header_value:
        return None, "missing Authorization header"
    parts = header_value.split(None, 1)
    if len(parts) != 2 or parts[0] != "Nostr":
        return None, "Authorization header must start with 'Nostr '"
    try:
        raw = base64.b64decode(parts[1], validate=True)
        event = json.loads(raw.decode("utf-8"))
    except Exception as error:
        return None, f"invalid base64 JSON auth event: {error}"

    if not isinstance(event, dict):
        return None, "auth event must be a JSON object"
    if event.get("kind") != 24242:
        return None, "auth event kind must be 24242"

    pubkey = event.get("pubkey")
    event_id = event.get("id")
    sig = event.get("sig")
    if not isinstance(pubkey, str) or not HEX64.match(pubkey):
        return None, "auth event has invalid pubkey"
    if not isinstance(event_id, str) or not HEX64.match(event_id):
        return None, "auth event has invalid id"
    if not isinstance(sig, str) or not HEX128.match(sig):
        return None, "auth event has invalid sig"

    tags = event.get("tags")
    if not isinstance(tags, list):
        return None, "auth event tags must be a list"

    verbs = []
    hashes = []
    expirations = []
    for tag in tags:
        if not isinstance(tag, list) or len(tag) < 2:
            continue
        key, val = tag[0], tag[1]
        if not isinstance(key, str) or not isinstance(val, str):
            continue
        if key == "t":
            verbs.append(val)
        elif key == "x":
            hashes.append(val.lower())
        elif key == "expiration":
            expirations.append(val)

    if expected_verb not in verbs:
        return None, f"auth event missing t={expected_verb} tag"

    if not expirations:
        return None, "auth event missing expiration tag"
    try:
        expiration = int(expirations[0])
    except ValueError:
        return None, "auth event expiration tag is not an integer"
    if expiration <= int(time.time()):
        return None, "auth event is expired"

    if expected_sha256 is not None and expected_sha256.lower() not in hashes:
        return None, f"auth event missing x={expected_sha256.lower()} tag"

    return pubkey.lower(), None


def descriptor(base_url: str, sha256: str, size: int, mime_type, uploaded: int):
    ext = None
    if mime_type:
        base_mime = mime_type.split(";", 1)[0].strip().lower()
        ext = MIME_EXTENSIONS.get(base_mime)
    suffix = f".{ext}" if ext else ""
    payload = {
        "url": f"{base_url}/{sha256}{suffix}",
        "sha256": sha256,
        "size": size,
        "uploaded": uploaded,
    }
    if mime_type:
        payload["type"] = mime_type
    return payload


def make_handler(store: BlossomStore, base_url_box: list, config):
    class BlossomHandler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format, *args):
            # Keep fixture logs quiet unless redirected.
            return

        def send_reason(self, status: int, reason: str):
            body = json.dumps({"message": reason}).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("X-Reason", reason)
            self.end_headers()
            self.wfile.write(body)

        def send_json(self, status: int, payload):
            body = json.dumps(payload).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def read_body(self) -> bytes:
            transfer_encoding = (self.headers.get("Transfer-Encoding") or "").lower()
            if "chunked" in transfer_encoding:
                chunks = bytearray()
                while True:
                    size_line = self.rfile.readline().strip()
                    if not size_line:
                        break
                    chunk_size = int(size_line.split(b";", 1)[0], 16)
                    if chunk_size == 0:
                        self.rfile.readline()
                        break
                    chunks.extend(self.rfile.read(chunk_size))
                    self.rfile.readline()
                return bytes(chunks)
            length_header = self.headers.get("Content-Length")
            if length_header is None:
                return b""
            return self.rfile.read(int(length_header))

        def do_PUT(self):
            parsed = urlsplit(self.path)
            if parsed.path != "/upload":
                self.send_reason(404, "unknown upload path")
                return

            data = self.read_body()
            sha256 = hashlib.sha256(data).hexdigest()

            header_hash = self.headers.get("X-SHA-256")
            if header_hash is not None and header_hash.strip().lower() != sha256:
                self.send_reason(400, "X-SHA-256 header does not match body digest")
                return

            pubkey, err = parse_auth_header(
                self.headers.get("Authorization"), "upload", sha256
            )
            if err is not None:
                self.send_reason(401, err)
                return

            content_type = self.headers.get("Content-Type")
            if content_type:
                content_type = content_type.strip()
            uploaded = int(time.time())
            stored_mime, stored_uploaded = store.put(
                sha256, data, content_type, pubkey, uploaded
            )
            self.send_json(
                200,
                descriptor(
                    base_url_box[0], sha256, len(data), stored_mime, stored_uploaded
                ),
            )

        def do_GET(self):
            parsed = urlsplit(self.path)
            path = parsed.path

            if path.startswith("/list/"):
                pubkey = path[len("/list/") :]
                if not HEX64.match(pubkey):
                    self.send_reason(400, "invalid pubkey in list path")
                    return
                if config.require_auth_list:
                    _, err = parse_auth_header(
                        self.headers.get("Authorization"), "list"
                    )
                    if err is not None:
                        self.send_reason(401, err)
                        return

                query = parse_qs(parsed.query)
                since = None
                until = None
                try:
                    if "since" in query:
                        since = int(query["since"][0])
                    if "until" in query:
                        until = int(query["until"][0])
                except ValueError:
                    self.send_reason(400, "invalid since/until query parameter")
                    return

                rows = store.list_for(pubkey.lower(), since=since, until=until)
                items = [
                    descriptor(base_url_box[0], h, size, mime, uploaded)
                    for (h, size, mime, uploaded) in rows
                ]
                self.send_json(200, items)
                return

            if config.status_get is not None:
                self.send_reason(
                    config.status_get, f"configured fault status {config.status_get}"
                )
                return

            segment = path.lstrip("/")
            if "/" in segment or not segment:
                self.send_reason(404, "invalid blob path")
                return
            hash_part = segment.split(".", 1)[0]
            if not HEX64.match(hash_part):
                self.send_reason(404, "invalid sha256 path segment")
                return
            sha256 = hash_part.lower()

            if config.require_auth_get:
                _, err = parse_auth_header(
                    self.headers.get("Authorization"), "get", sha256
                )
                if err is not None:
                    self.send_reason(401, err)
                    return

            found = store.get(sha256)
            if found is None:
                self.send_reason(404, "blob not found")
                return

            data, mime_type = found
            if config.corrupt_get:
                if data:
                    corrupted = bytearray(data)
                    corrupted[0] ^= 0xFF
                    data = bytes(corrupted)
                else:
                    data = b"corrupted"

            self.send_response(200)
            self.send_header("Content-Type", mime_type or "application/octet-stream")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_DELETE(self):
            parsed = urlsplit(self.path)
            segment = parsed.path.lstrip("/")
            if "/" in segment or not HEX64.match(segment):
                self.send_reason(400, "invalid sha256 in delete path")
                return
            sha256 = segment.lower()

            pubkey, err = parse_auth_header(
                self.headers.get("Authorization"), "delete", sha256
            )
            if err is not None:
                self.send_reason(401, err)
                return

            outcome = store.delete(sha256, pubkey)
            if outcome == "not_found":
                self.send_reason(404, "blob not found")
                return
            if outcome == "forbidden":
                self.send_reason(403, "only uploader may delete blob")
                return
            self.send_json(200, {})

    return BlossomHandler


def serve(args):
    store = BlossomStore()
    base_url_box = [""]
    handler = make_handler(store, base_url_box, args)
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    server.daemon_threads = True
    port = server.server_address[1]
    base_url = f"http://127.0.0.1:{port}"
    base_url_box[0] = base_url

    stop_event = threading.Event()

    def request_shutdown(_signum=None, _frame=None):
        if not stop_event.is_set():
            stop_event.set()
            threading.Thread(target=server.shutdown, daemon=True).start()

    signal.signal(signal.SIGTERM, request_shutdown)
    signal.signal(signal.SIGINT, request_shutdown)

    if args.ttl is not None and args.ttl > 0:
        timer = threading.Timer(args.ttl, request_shutdown)
        timer.daemon = True
        timer.start()

    print(json.dumps({"address": base_url, "pid": os.getpid()}), flush=True)

    if args.detach_stdio:
        with open(os.devnull, "rb") as devnull_in, open(os.devnull, "wb") as devnull_out:
            os.dup2(devnull_in.fileno(), 0)
            os.dup2(devnull_out.fileno(), 1)
            os.dup2(devnull_out.fileno(), 2)

    try:
        server.serve_forever(poll_interval=0.2)
    finally:
        server.server_close()
    return 0


def start_detached(args):
    cmd = [
        sys.executable,
        "-u",
        str(Path(__file__).resolve()),
        "--serve",
        "--detach-stdio",
        "--ttl",
        str(args.ttl),
    ]
    if args.require_auth_get:
        cmd.append("--require-auth-get")
    if args.require_auth_list:
        cmd.append("--require-auth-list")
    if args.corrupt_get:
        cmd.append("--corrupt-get")
    if args.status_get is not None:
        cmd.extend(["--status-get", str(args.status_get)])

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
        description="Disposable loopback Blossom (BUD-01/BUD-02) server fixture."
    )
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument(
        "--start",
        action="store_true",
        help="return ready JSON for one detached, TTL-owned Blossom server",
    )
    modes.add_argument("--serve", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument(
        "--detach-stdio", action="store_true", help=argparse.SUPPRESS
    )
    parser.add_argument(
        "--ttl",
        type=float,
        default=180.0,
        help="absolute lifetime in seconds (default: 180)",
    )
    parser.add_argument(
        "--require-auth-get",
        action="store_true",
        help="require kind 24242 'get' auth on GET /<sha256>",
    )
    parser.add_argument(
        "--require-auth-list",
        action="store_true",
        help="require kind 24242 'list' auth on GET /list/<pubkey>",
    )
    parser.add_argument(
        "--corrupt-get",
        action="store_true",
        help="corrupt response bytes on GET /<sha256> to trigger SHA-256 fallback",
    )
    parser.add_argument(
        "--status-get",
        type=int,
        default=None,
        help="always respond with this HTTP status code on GET /<sha256>",
    )
    return parser.parse_args()


if __name__ == "__main__":
    arguments = parse_arguments()
    if arguments.start:
        raise SystemExit(start_detached(arguments))
    raise SystemExit(serve(arguments))
