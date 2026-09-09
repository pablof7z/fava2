#!/usr/bin/env python3
import asyncio
import argparse
import contextlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import struct
import sys
import tempfile
import time
import secrets
import re
import urllib.request
from urllib.parse import urlsplit

TOTAL_SECONDS = float(os.environ.get("FAVA_E2E_TOTAL_TIMEOUT_SECONDS", "300"))
CLEANUP_SECONDS = float(os.environ.get("FAVA_E2E_CLEANUP_TIMEOUT_SECONDS", "2"))
STARTUP_SECONDS = 10.0


class Launcher:
    def __init__(self, app_command):
        self.here = Path(__file__).resolve().parent
        self.app_command = app_command
        self.deadline = time.monotonic() + TOTAL_SECONDS
        self.processes = {}
        self.commands = {}
        self.groups = {}
        self.group_readers = {}
        self.decline_audit_reader = None
        self.decline_audit_expected_closes = None
        self.store_ready_writer = None
        self.silence_receipt_socket = None
        self.drainers = []
        self.work = Path(
            tempfile.mkdtemp(
                prefix="fava2-e2e-run.", dir=os.environ.get("TEST_TMPDIR")
            )
        )
        self.record_path = self.work.parent / f"{self.work.name}.identity.json"
        self.write_record()

    def write_record(self):
        record = {
            "work": str(self.work),
            "processes": {
                label: {
                    "command": self.commands[label],
                    "executable": os.path.realpath(self.commands[label][0]),
                    "pid": process.pid,
                    "process_group": self.groups[label],
                }
                for label, process in self.processes.items()
            },
        }
        temporary = self.record_path.with_suffix(".tmp")
        temporary.write_text(json.dumps(record, sort_keys=True), encoding="utf-8")
        os.replace(temporary, self.record_path)

    def remaining(self):
        return max(0.0, self.deadline - time.monotonic())

    async def spawn(self, label, command, **kwargs):
        ownership_reader, ownership_writer = os.pipe()
        inherited = tuple(kwargs.pop("pass_fds", ())) + (ownership_writer,)
        environment = dict(kwargs.pop("env", os.environ))
        environment["FAVA_E2E_OWNERSHIP_FD"] = str(ownership_writer)

        async def create_and_register():
            try:
                process = await asyncio.create_subprocess_exec(
                    *command,
                    start_new_session=True,
                    pass_fds=inherited,
                    env=environment,
                    **kwargs,
                )
            except BaseException:
                os.close(ownership_reader)
                raise
            finally:
                os.close(ownership_writer)
            self.processes[label] = process
            self.groups[label] = process.pid
            self.commands[label] = [str(argument) for argument in command]
            self.group_readers[label] = ownership_reader
            self.write_record()
            return process

        creation = asyncio.create_task(create_and_register())
        try:
            return await asyncio.shield(creation)
        except asyncio.CancelledError:
            # Registration must finish before cancellation can enter cleanup.
            # Repeated cancellation still cannot strand a newly created group.
            while not creation.done():
                try:
                    await asyncio.shield(creation)
                except asyncio.CancelledError:
                    continue
            creation.result()
            raise

    @staticmethod
    def loopback_endpoint(line, prefix):
        if not line.startswith(prefix):
            return None
        endpoint = line.removeprefix(prefix)
        parsed = urlsplit(endpoint)
        try:
            port = parsed.port
        except ValueError:
            return None
        if (
            parsed.scheme != "ws"
            or parsed.hostname != "127.0.0.1"
            or port is None
            or port == 0
            or parsed.path not in ("", "/")
            or parsed.query
            or parsed.fragment
        ):
            return None
        return endpoint

    async def readiness_failure(self, label, process, captured):
        try:
            await asyncio.wait_for(process.wait(), 1)
        except asyncio.TimeoutError:
            status = "unknown (stdout closed while child remained running)"
        else:
            status = str(process.returncode)
        detail = bytes(captured).decode(errors="replace").rstrip() or "<no child output>"
        return RuntimeError(
            f"{label} exited before readiness (exit={status}); child output:\n{detail}"
        )

    async def read_relay_ready(self, label, process, prefix, log):
        async def read_until_bound():
            captured = bytearray()
            with log.open("ab") as output:
                while True:
                    line = await process.stdout.readline()
                    if not line:
                        raise await self.readiness_failure(label, process, captured)
                    output.write(line)
                    output.flush()
                    captured.extend(line)
                    endpoint = self.loopback_endpoint(
                        line.decode(errors="replace").rstrip(), prefix
                    )
                    if endpoint is not None:
                        return endpoint

        endpoint = await asyncio.wait_for(read_until_bound(), STARTUP_SECONDS)
        self.drainers.append(asyncio.create_task(self.drain(process.stdout, log)))
        return endpoint

    async def drain(self, stream, log):
        with log.open("ab") as output:
            while True:
                line = await stream.readline()
                if not line:
                    return
                output.write(line)
                output.flush()

    async def start_relay(self, label, binary):
        environment = os.environ.copy()
        environment.update(
            FAVA_E2E_RELAY_BIN=binary,
            FAVA_E2E_RELAY_PORT="0",
            TMPDIR=str(self.work),
        )
        process = await self.spawn(
            label,
            [str(self.here / "run-local-relay.sh")],
            env=environment,
            cwd=str(self.work),
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        return await self.read_relay_ready(
            label,
            process,
            "RELAY_BOUND=",
            self.work / f"{label}.log",
        )

    async def fresh_nostr_secret(self, verify_bin):
        secret = secrets.token_hex(32)
        async def helper(mode):
            process = await asyncio.create_subprocess_exec(
                verify_bin, mode, secret,
                stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
            )
            stdout, stderr = await asyncio.wait_for(process.communicate(), 5)
            if process.returncode:
                raise RuntimeError(f"could not derive disposable NIP-11 key: {stderr.decode().strip()}")
            return stdout.decode().strip()

        pubkey = await helper("pubkey")
        if len(pubkey) != 64 or any(character not in "0123456789abcdef" for character in pubkey):
            raise RuntimeError("NIP-11 key helper returned an invalid public key")
        return secret, await helper("nsec"), pubkey

    async def start_nip11_relay(self, label, binary, verify_bin):
        backend_label = f"{label} backend"
        backend = await self.start_relay(backend_label, binary)
        _, secret, pubkey = await self.fresh_nostr_secret(verify_bin)
        process = await self.spawn(
            label,
            [
                sys.executable,
                "-u",
                str(self.here / "run-nip11-proxy.py"),
                "--port",
                "0",
                "--upstream-port",
                str(urlsplit(backend).port),
                "--pubkey",
                pubkey,
                "--initial-self",
            ],
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        endpoint = await self.read_relay_ready(
            label,
            process,
            "NIP11_BOUND=",
            self.work / f"{label}.log",
        )
        return endpoint, secret

    async def start_mutable_nip11_relay(self, label, binary, verify_bin):
        backend_label = f"{label} backend"
        backend = await self.start_relay(backend_label, binary)
        _, secret, pubkey = await self.fresh_nostr_secret(verify_bin)
        # This path is resolved from the owned working directory supplied by
        # spawn(), so its sockaddr remains well below Darwin's length limit.
        control = Path("nip11-control.sock")
        process = await self.spawn(
            label,
            [
                sys.executable, "-u", str(self.here / "run-nip11-proxy.py"),
                "--port", "0", "--upstream-port", str(urlsplit(backend).port),
                "--pubkey", pubkey, "--control-socket", str(control),
            ],
            cwd=str(self.work),
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        endpoint = await self.read_relay_ready(label, process, "NIP11_BOUND=", self.work / f"{label}.log")
        return endpoint, secret, str(control)

    async def start_group_relay(self, label, binary, verify_bin):
        """Start one owned Verse NIP-29 relay from its post-bind source contract."""
        secret, _, pubkey = await self.fresh_nostr_secret(verify_bin)
        config_dir = self.work / label.replace(" ", "-") / "config"
        database = self.work / label.replace(" ", "-") / "database"
        config_dir.mkdir(parents=True)
        database.mkdir()
        (config_dir / "settings.yml").write_text(
            "relay:\n"
            f'  relay_secret_key: "{secret}"\n'
            '  local_addr: "127.0.0.1:0"\n'
            '  relay_url: "ws://127.0.0.1:0"\n'
            f'  db_path: "{database}"\n'
            "  max_limit: 10\n"
            "  max_subscriptions: 10\n",
            encoding="utf-8",
        )
        environment = os.environ.copy()
        environment["TMPDIR"] = str(self.work)
        process = await self.spawn(
            label,
            [binary, "--config-dir", str(config_dir)],
            env=environment,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )

        async def read_ready():
            captured = bytearray()
            with (self.work / f"{label}.log").open("ab") as log:
                while True:
                    line = await process.stdout.readline()
                    if not line:
                        raise await self.readiness_failure(label, process, captured)
                    log.write(line)
                    log.flush()
                    captured.extend(line)
                    match = re.search(
                        r"READY endpoint=(127\.0\.0\.1:[0-9]+) relay_url=(ws://127\.0\.0\.1:[0-9]+)",
                        line.decode(errors="replace"),
                    )
                    if match is not None:
                        endpoint = match.group(2)
                        if endpoint != f"ws://{match.group(1)}":
                            raise RuntimeError(f"{label} reported mismatched NIP-42 URL")
                        if self.loopback_endpoint(endpoint, "") is None:
                            raise RuntimeError(f"{label} reported an invalid bound endpoint")
                        return endpoint

        endpoint = await asyncio.wait_for(read_ready(), STARTUP_SECONDS)
        self.drainers.append(asyncio.create_task(self.drain(process.stdout, self.work / f"{label}.log")))

        def read_document():
            address = urlsplit(endpoint).netloc
            request = urllib.request.Request(
                f"http://{address}/", headers={"Accept": "application/nostr+json"}
            )
            with urllib.request.urlopen(request, timeout=2) as response:
                return json.load(response)

        try:
            document = await asyncio.wait_for(asyncio.to_thread(read_document), 5)
        except Exception as error:
            raise RuntimeError(f"{label} NIP-11 readiness request failed: {error!r}") from error
        if document.get("self") != pubkey or document.get("pubkey") != pubkey:
            raise RuntimeError(f"{label} NIP-11 self does not match its disposable signing key")
        if 29 not in document.get("supported_nips", []):
            raise RuntimeError(f"{label} does not advertise NIP-29")
        return endpoint

    async def start_failure_endpoint(self):
        process = await self.spawn(
            "failure endpoint",
            [sys.executable, "-u", str(self.here / "run-failure-endpoint.py"), "0"],
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        try:
            line = await asyncio.wait_for(process.stdout.readline(), STARTUP_SECONDS)
        except asyncio.TimeoutError as error:
            raise RuntimeError("owned failure endpoint readiness exceeded ten seconds") from error
        endpoint = self.loopback_endpoint(
            line.decode(errors="replace").rstrip(), "FAILURE_BOUND="
        )
        if endpoint is None:
            raise RuntimeError("owned failure endpoint exited before readiness")
        self.drainers.append(
            asyncio.create_task(self.drain(process.stdout, self.work / "failure.log"))
        )
        port = urlsplit(endpoint).port
        await asyncio.wait_for(asyncio.to_thread(self.reset_connection, port), 5)
        response = await asyncio.wait_for(asyncio.to_thread(self.read_refusal, port), 5)
        if not response.startswith(b"HTTP/1.1 503"):
            raise RuntimeError("owned failure endpoint did not refuse with HTTP 503")
        if process.returncode is not None:
            raise RuntimeError("owned failure endpoint died during its disconnect fault check")
        return endpoint

    async def start_post_handshake_close_endpoint(self):
        process = await self.spawn(
            "post-handshake close endpoint",
            [sys.executable, "-u", str(self.here / "run-post-handshake-close.py"), "0"],
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        endpoint = await self.read_relay_ready(
            "post-handshake close endpoint",
            process,
            "POST_HANDSHAKE_CLOSE_BOUND=",
            self.work / "post-handshake-close.log",
        )
        await asyncio.wait_for(
            asyncio.to_thread(self.verify_post_handshake_upgrade, urlsplit(endpoint).port), 5
        )
        if process.returncode is not None:
            raise RuntimeError("owned post-handshake close endpoint died during its readiness check")
        return endpoint

    async def start_publication_relay(self, label, mode):
        ready_reader = ready_writer = None
        environment = os.environ.copy()
        if mode == "store-barrier":
            ready_reader, ready_writer = os.pipe()
            environment["FAVA_E2E_STORE_READY_FD"] = str(ready_reader)
        if mode == "silence":
            self.silence_receipt_socket = "silence-receipt.sock"
        process = await self.spawn(
            label,
            [
                sys.executable,
                "-u",
                str(self.here / "run-publication-relay.py"),
                "--mode",
                mode,
            ] + (
                ["--silence-receipt-socket", self.silence_receipt_socket]
                if mode == "silence"
                else []
            ),
            env=environment,
            cwd=str(self.work) if mode == "silence" else None,
            pass_fds=() if ready_reader is None else (ready_reader,),
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        if ready_reader is not None:
            os.close(ready_reader)
            self.store_ready_writer = ready_writer
        return await self.read_relay_ready(
            label,
            process,
            "PUBLICATION_BOUND=",
            self.work / f"{label}.log",
        )

    @staticmethod
    def reset_connection(port):
        with socket.create_connection(("127.0.0.1", port), timeout=2) as connection:
            connection.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))

    @staticmethod
    def read_refusal(port):
        with socket.create_connection(("127.0.0.1", port), timeout=2) as connection:
            return connection.recv(128)

    @staticmethod
    def verify_post_handshake_upgrade(port):
        key = "dGhlIHNhbXBsZSBub25jZQ=="
        request = (
            "GET / HTTP/1.1\r\n"
            f"Host: 127.0.0.1:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        ).encode("ascii")
        with socket.create_connection(("127.0.0.1", port), timeout=2) as connection:
            connection.settimeout(2)
            connection.sendall(request)
            response = bytearray()
            while b"\r\n\r\n" not in response and len(response) <= 16_384:
                chunk = connection.recv(4_096)
                if not chunk:
                    break
                response.extend(chunk)
            if not response.startswith(b"HTTP/1.1 101") or b"\r\n\r\n" not in response:
                raise RuntimeError("owned close endpoint did not complete a WebSocket handshake")

    async def monitor_app(self, command, environment, required, cwd=None):
        app = await self.spawn(
            "app",
            command,
            env=environment,
            cwd=None if cwd is None else str(cwd),
            stdout=asyncio.subprocess.PIPE if self.store_ready_writer is not None else None,
        )
        app_output = None
        if app.stdout is not None:
            app_output = asyncio.create_task(self.watch_publication_app_output(app.stdout))
        fault = os.environ.get("FAVA_E2E_FAULT_REQUIRED_FIXTURE")
        if fault:
            labels = {
                "ordinary": "ordinary relay",
                "indexer": "indexer relay",
                "fallback": "fallback relay",
                "failure": "failure endpoint",
            }
            if any(label.startswith("NIP-42 relay") for label in required):
                labels["auth"] = next(label for label in required if label.startswith("NIP-42 relay"))
            if "post-handshake close endpoint" in required:
                labels["post-close"] = "post-handshake close endpoint"
            if fault not in labels:
                raise RuntimeError("invalid FAVA_E2E_FAULT_REQUIRED_FIXTURE")
            self.signal_group(self.processes[labels[fault]], signal.SIGTERM)

        waiters = {
            asyncio.create_task(self.processes[label].wait()): label for label in required
        }
        app_waiter = asyncio.create_task(app.wait())
        waiters[app_waiter] = "app"
        done, pending = await asyncio.wait(waiters, return_when=asyncio.FIRST_COMPLETED)
        completed = next(iter(done))
        label = waiters[completed]
        status = completed.result()
        for task in pending:
            task.cancel()
        await asyncio.gather(*pending, return_exceptions=True)
        if label != "app":
            self.signal_group(app, signal.SIGTERM)
            raise RuntimeError(f"required fixture exited while the app was running: {label}")
        if status != 0:
            raise RuntimeError(f"app exited {status}")
        if app_output is not None:
            await app_output
        if self.store_ready_writer is not None:
            raise RuntimeError("publication-progress exited without its store-failure readiness marker")
        for required_label in required:
            if self.processes[required_label].returncode is not None:
                raise RuntimeError(
                    f"required fixture exited before the app completed: {required_label}"
                )

    async def watch_publication_app_output(self, stream):
        marker = re.compile(
            r"publication-progress store-failure-ready publication=[0-9a-f]{32} event=[0-9a-f]{64}\n"
        )
        while line := await stream.readline():
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()
            text = line.decode(errors="replace")
            if marker.fullmatch(text):
                if self.store_ready_writer is None:
                    raise RuntimeError("publication-progress emitted more than one store-failure readiness marker")
                os.write(self.store_ready_writer, b"ready\n")
                os.close(self.store_ready_writer)
                self.store_ready_writer = None

    async def start_auth_relay(self, mode, verify_bin, audit_expected_closes=None):
        audit_reader = audit_writer = None
        environment = os.environ.copy()
        if mode == "decline-audit":
            audit_reader, audit_writer = os.pipe()
            environment["FAVA_E2E_AUDIT_FD"] = str(audit_writer)
        process = await self.spawn(
            f"NIP-42 relay ({mode})",
            [
                sys.executable,
                "-u",
                str(self.here / "nip42_relay.py"),
                "--port",
                "0",
                "--mode",
                mode,
                "--verify-bin",
                verify_bin,
            ],
            env=environment,
            pass_fds=() if audit_writer is None else (audit_writer,),
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        if audit_writer is not None:
            os.close(audit_writer)
            self.decline_audit_reader = audit_reader
            self.decline_audit_expected_closes = audit_expected_closes
        return await self.read_relay_ready(
            f"NIP-42 relay ({mode})",
            process,
            "AUTH_BOUND=",
            self.work / f"auth-{mode}.log",
        )

    async def require_decline_audit(self):
        reader = self.decline_audit_reader
        expected_closes = self.decline_audit_expected_closes
        if reader is None or expected_closes is None:
            raise RuntimeError("ordinary-auth-decline did not receive an audit descriptor")
        loop = asyncio.get_running_loop()
        complete = loop.create_future()
        lines = []
        buffered = bytearray()
        os.set_blocking(reader, False)

        def readable():
            try:
                data = os.read(reader, 4_096)
            except BlockingIOError:
                return
            if not data:
                if not complete.done():
                    complete.set_exception(RuntimeError("ordinary-auth-decline audit closed early"))
                return
            buffered.extend(data)
            while b"\n" in buffered:
                line, _, rest = buffered.partition(b"\n")
                buffered[:] = rest
                lines.append(line.decode("ascii", "replace"))
            if "auth" in lines and not complete.done():
                complete.set_exception(RuntimeError("ordinary-auth-decline received AUTH"))
            if lines.count("closed") == expected_closes and not complete.done():
                complete.set_result(None)

        loop.add_reader(reader, readable)
        try:
            await asyncio.wait_for(complete, STARTUP_SECONDS)
        finally:
            loop.remove_reader(reader)
            os.close(reader)
            self.decline_audit_reader = None
            self.decline_audit_expected_closes = None
        if lines.count("open") != expected_closes or lines.count("closed") != expected_closes:
            raise RuntimeError(f"decline audit expected {expected_closes} challenged closed connections, saw {lines!r}")

    @staticmethod
    def required_executable(name):
        value = os.environ.get(name)
        if not value:
            raise RuntimeError(f"{name} must name a declared fixture executable")
        if not os.path.isfile(value) or not os.access(value, os.X_OK):
            raise RuntimeError(f"{name} is not an executable fixture input: {value}")
        return value

    async def run(self):
        profile = os.environ.get("FAVA_E2E_PROFILE", "ordinary")
        auth_modes = {
            "auth-accept": "accept",
            "auth-decline": "reject",
            "auth-refuse": "accept-refuse",
            "auth-silence": "silence",
            "auth-stale": "stale",
        }
        environment = os.environ.copy()
        if profile == "ordinary" or profile.startswith("ordinary-auth-"):
            binary = self.required_executable("FAVA_E2E_ORDINARY_RELAY_BIN")
            ordinary = await self.start_relay("ordinary relay", binary)
            indexer = await self.start_relay("indexer relay", binary)
            fallback = await self.start_relay("fallback relay", binary)
            failure = await self.start_failure_endpoint()
            required = ["ordinary relay", "indexer relay", "fallback relay", "failure endpoint"]
            environment.update(
                FAVA_E2E_RELAY_URL=ordinary,
                FAVA_E2E_INDEXER_URL=indexer,
                FAVA_E2E_FALLBACK_URL=fallback,
                FAVA_E2E_FAILURE_INDEXER_URL=failure,
            )
            if profile != "ordinary":
                auth_profile = profile.removeprefix("ordinary-")
                if auth_profile not in auth_modes:
                    raise RuntimeError(f"unknown FAVA_E2E_PROFILE: {profile}")
                mode = "decline-audit" if profile == "ordinary-auth-decline" else auth_modes[auth_profile]
                relay = await self.start_auth_relay(
                    mode,
                    self.required_executable("FAVA_E2E_NIP01_WIRE_BIN"),
                    3 if mode == "decline-audit" else None,
                )
                required.append(f"NIP-42 relay ({mode})")
                environment.update(
                    FAVA_E2E_AUTH_RELAY_URL=relay,
                    FAVA_E2E_AUTH_MODE=mode,
                )
        elif profile in auth_modes:
            verify_bin = self.required_executable("FAVA_E2E_NIP01_WIRE_BIN")
            mode = auth_modes[profile]
            relay = await self.start_auth_relay(mode, verify_bin)
            required = [f"NIP-42 relay ({mode})"]
            environment.update(
                FAVA_E2E_RELAY_URL=relay,
                FAVA_E2E_AUTH_RELAY_URL=relay,
                FAVA_E2E_AUTH_MODE=mode,
            )
        elif profile == "auth-matrix":
            verify_bin = self.required_executable("FAVA_E2E_NIP01_WIRE_BIN")
            modes = {
                "FAVA_E2E_AUTH_ACCEPT_URL": ("accept", None),
                "FAVA_E2E_AUTH_DECLINE_URL": ("decline-audit", 1),
                "FAVA_E2E_AUTH_REJECT_URL": ("reject", None),
                "FAVA_E2E_AUTH_RESTRICTED_URL": ("accept-refuse", None),
                "FAVA_E2E_AUTH_STALE_URL": ("stale", None),
            }
            relays = {
                name: await self.start_auth_relay(mode, verify_bin, expected_closes)
                for name, (mode, expected_closes) in modes.items()
            }
            required = [f"NIP-42 relay ({mode})" for mode, _ in modes.values()]
            environment.update(relays)
        elif profile == "post-handshake-close":
            endpoint = await self.start_post_handshake_close_endpoint()
            required = ["post-handshake close endpoint"]
            environment.update(
                FAVA_E2E_FAILURE_URL=endpoint,
                FAVA_E2E_POST_HANDSHAKE_CLOSE_URL=endpoint,
            )
        elif profile == "publication-progress":
            binary = self.required_executable("FAVA_E2E_ORDINARY_RELAY_BIN")
            accept = await self.start_relay("accept relay", binary)
            refuse = await self.start_publication_relay("refuse relay", "refuse")
            silence = await self.start_publication_relay("silence relay", "silence")
            failure = await self.start_post_handshake_close_endpoint()
            indexer = await self.start_relay("indexer relay", binary)
            later = await self.start_relay("later relay", binary)
            store_failure = await self.start_publication_relay("store failure relay", "store-barrier")
            required = [
                "accept relay",
                "refuse relay",
                "silence relay",
                "post-handshake close endpoint",
                "indexer relay",
                "later relay",
                "store failure relay",
            ]
            environment.update(
                FAVA_E2E_ACCEPT_URL=accept,
                FAVA_E2E_REFUSE_URL=refuse,
                FAVA_E2E_SILENCE_URL=silence,
                FAVA_E2E_SILENCE_RECEIPT_SOCKET=self.silence_receipt_socket,
                FAVA_E2E_FAILURE_URL=failure,
                FAVA_E2E_INDEXER_URL=indexer,
                FAVA_E2E_LATER_URL=later,
                FAVA_E2E_STORE_FAILURE_URL=store_failure,
                FAVA_E2E_PUBLICATION_STORE_PATH=str(self.work / "publication-store.redb"),
            )
        elif profile == "reactive-feed":
            binary = self.required_executable("FAVA_E2E_ORDINARY_RELAY_BIN")
            verify_bin = self.required_executable("FAVA_E2E_NIP01_WIRE_BIN")
            discovery = await self.start_relay("ordinary relay", binary)
            indexer, indexer_secret = await self.start_nip11_relay("indexer relay", binary, verify_bin)
            fallback, fallback_secret = await self.start_nip11_relay("fallback relay", binary, verify_bin)
            required = [
                "ordinary relay",
                "indexer relay backend",
                "indexer relay",
                "fallback relay backend",
                "fallback relay",
            ]
            environment.update(
                FAVA_E2E_RELAY_URL=discovery,
                FAVA_E2E_INDEXER_URL=indexer,
                FAVA_E2E_FALLBACK_URL=fallback,
                FAVA_E2E_INDEXER_SECRET_KEY=indexer_secret,
                FAVA_E2E_FALLBACK_SECRET_KEY=fallback_secret,
            )
        elif profile == "simple-groups-qualification":
            binary = self.required_executable("FAVA_E2E_ORDINARY_RELAY_BIN")
            verify_bin = self.required_executable("FAVA_E2E_NIP01_WIRE_BIN")
            endpoint, secret, control = await self.start_mutable_nip11_relay(
                "qualification relay", binary, verify_bin
            )
            required = ["qualification relay backend", "qualification relay"]
            environment.update(
                FAVA_E2E_NIP11_RELAY_URL=endpoint,
                FAVA_E2E_NIP11_HOST_NSEC=secret,
                FAVA_E2E_NIP11_CONTROL_SOCKET=control,
            )
        elif profile == "simple-groups":
            verify_bin = self.required_executable("FAVA_E2E_NIP01_WIRE_BIN")
            group_binary = self.required_executable("FAVA_E2E_GROUP_RELAY_BIN")
            ordinary_binary = self.required_executable("FAVA_E2E_ORDINARY_RELAY_BIN")
            relay_a = await self.start_group_relay("group relay A", group_binary, verify_bin)
            relay_b = await self.start_group_relay("group relay B", group_binary, verify_bin)
            qualification, secret, control = await self.start_mutable_nip11_relay(
                "qualification relay", ordinary_binary, verify_bin
            )
            required = [
                "group relay A",
                "group relay B",
                "qualification relay backend",
                "qualification relay",
            ]
            environment.update(
                FAVA_E2E_NIP29_RELAY_A_URL=relay_a,
                FAVA_E2E_NIP29_RELAY_B_URL=relay_b,
                FAVA_E2E_NIP11_RELAY_URL=qualification,
                FAVA_E2E_NIP11_HOST_NSEC=secret,
                FAVA_E2E_NIP11_CONTROL_SOCKET=control,
            )
        else:
            raise RuntimeError(f"unknown FAVA_E2E_PROFILE: {profile}")
        override = os.environ.get("FAVA_E2E_TEST_APP_COMMAND_JSON")
        command = json.loads(override) if override else self.app_command
        if not isinstance(command, list) or not command or not all(
            isinstance(argument, str) for argument in command
        ):
            raise RuntimeError("the E2E app command must be a non-empty JSON string array")
        await self.monitor_app(
            command,
            environment,
            required,
            self.work
            if profile in ("simple-groups", "simple-groups-qualification", "publication-progress")
            else None,
        )
        if profile in ("ordinary-auth-decline", "auth-matrix") and self.decline_audit_reader is not None:
            await self.require_decline_audit()

    @staticmethod
    def signal_group(process, sig):
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, sig)

    @staticmethod
    async def wait_for_ownership_close(reader):
        """Observe descriptor EOF; it is not evidence that a process group exited."""
        loop = asyncio.get_running_loop()
        closed = loop.create_future()
        os.set_blocking(reader, False)

        def readable():
            try:
                data = os.read(reader, 1)
            except BlockingIOError:
                return
            if not data and not closed.done():
                closed.set_result(None)

        loop.add_reader(reader, readable)
        try:
            await closed
        finally:
            loop.remove_reader(reader)

    @staticmethod
    def group_exists(group):
        """Make one post-cleanup POSIX group-existence observation."""
        try:
            os.killpg(group, 0)
        except ProcessLookupError:
            return False
        except PermissionError:
            return True
        return True

    async def cleanup(self):
        groups = dict(self.groups)
        for group in groups.values():
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(group, signal.SIGTERM)

        endings = {
            label: asyncio.create_task(self.wait_for_ownership_close(reader))
            for label, reader in self.group_readers.items()
        }
        pending = set(endings.values())
        if pending:
            _, pending = await asyncio.wait(pending, timeout=CLEANUP_SECONDS)
        for group in groups.values():
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(group, signal.SIGKILL)
        if pending:
            _, pending = await asyncio.wait(pending, timeout=1)

        descriptor_closed = not pending
        if not descriptor_closed:
            missing = ", ".join(
                label for label, task in endings.items() if task in pending
            )
            print(
                f"ownership descriptors remained open after owned group cleanup: {missing}",
                file=sys.stderr,
            )
        for task in pending:
            task.cancel()
        await asyncio.gather(*endings.values(), return_exceptions=True)
        for reader in self.group_readers.values():
            with contextlib.suppress(OSError):
                os.close(reader)
        self.group_readers.clear()
        if self.decline_audit_reader is not None:
            with contextlib.suppress(OSError):
                os.close(self.decline_audit_reader)
            self.decline_audit_reader = None
            self.decline_audit_expected_closes = None
        if self.store_ready_writer is not None:
            with contextlib.suppress(OSError):
                os.close(self.store_ready_writer)
            self.store_ready_writer = None

        leader_waits = [asyncio.create_task(process.wait()) for process in self.processes.values()]
        leader_pending = set(leader_waits)
        if leader_pending:
            _, leader_pending = await asyncio.wait(leader_pending, timeout=1)
        for task in leader_pending:
            task.cancel()
        await asyncio.gather(*leader_waits, return_exceptions=True)

        remaining_groups = [label for label, group in groups.items() if self.group_exists(group)]
        missing_leaders = [
            label for label, process in self.processes.items() if process.returncode is None
        ]
        leaders_exited = not leader_pending and not missing_leaders
        if remaining_groups:
            print(
                "owned process groups still exist after TERM/KILL: " + ", ".join(remaining_groups),
                file=sys.stderr,
            )
        if not leaders_exited:
            print(
                "owned process leaders did not exit after TERM/KILL: " + ", ".join(missing_leaders),
                file=sys.stderr,
            )
        for task in self.drainers:
            task.cancel()
        await asyncio.gather(*self.drainers, return_exceptions=True)
        self.groups.clear()
        self.processes.clear()
        self.commands.clear()
        lifecycle_terminated = descriptor_closed and leaders_exited and not remaining_groups
        if lifecycle_terminated:
            shutil.rmtree(self.work, ignore_errors=True)
            with contextlib.suppress(FileNotFoundError):
                self.record_path.unlink()
        else:
            print(f"retained owned-fixture identity record: {self.record_path}", file=sys.stderr)
        return lifecycle_terminated

async def supervised(app_command):
    launcher = Launcher(app_command)
    stop = asyncio.Event()
    received_signal = {"value": None}
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        with contextlib.suppress(NotImplementedError):
            loop.add_signal_handler(
                sig,
                lambda caught=sig: (received_signal.__setitem__("value", caught), stop.set()),
            )

    work = asyncio.create_task(launcher.run())
    stopping = asyncio.create_task(stop.wait())
    status = 0
    try:
        done, _ = await asyncio.wait(
            [work, stopping],
            timeout=launcher.remaining(),
            return_when=asyncio.FIRST_COMPLETED,
        )
        if not done:
            print(
                f"complete fixture and app deadline exceeded {TOTAL_SECONDS:g} seconds",
                file=sys.stderr,
            )
            status = 124
        elif stopping in done and stop.is_set():
            status = 128 + received_signal["value"]
        else:
            try:
                await work
            except Exception as error:
                print(error, file=sys.stderr)
                status = 1
    finally:
        work.cancel()
        stopping.cancel()
        await asyncio.gather(work, stopping, return_exceptions=True)
        if not await launcher.cleanup() and status == 0:
            status = 1
    return status


def parse_app_command():
    parser = argparse.ArgumentParser(
        description="Run one E2E app against the shared disposable loopback fixtures."
    )
    parser.add_argument(
        "app",
        nargs=argparse.REMAINDER,
        help="app executable and arguments, separated from launcher arguments by --",
    )
    args = parser.parse_args()
    command = args.app
    if command[:1] == ["--"]:
        command = command[1:]
    return command


if __name__ == "__main__":
    raise SystemExit(asyncio.run(supervised(parse_app_command())))
