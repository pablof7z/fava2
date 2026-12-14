#!/usr/bin/env python3
import asyncio
import argparse
import contextlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit

STARTUP_SECONDS = 10.0
PLACEHOLDER = re.compile(r"\{([a-z_]+)\}")


class Launcher:
    def __init__(
        self,
        app_command,
        profile="ordinary",
        relay_bin=None,
        total_seconds=300.0,
        cleanup_seconds=2.0,
        fault_required_fixture=None,
    ):
        self.here = Path(__file__).resolve().parent
        self.app_command = app_command
        self.profile = profile
        self.relay_bin = relay_bin
        self.total_seconds = total_seconds
        self.cleanup_seconds = cleanup_seconds
        self.fault_required_fixture = fault_required_fixture
        self.deadline = time.monotonic() + total_seconds
        self.processes = {}
        self.commands = {}
        self.groups = {}
        self.group_readers = {}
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

    async def start_relay(self, label, binary, nip29=False):
        environment = os.environ.copy()
        environment.update(
            FAVA_E2E_RELAY_BIN=binary,
            FAVA_E2E_RELAY_PORT="0",
            TMPDIR=str(self.work),
        )
        process = await self.spawn(
            label,
            [str(self.here / "run-local-relay.sh")] + (["--nip29"] if nip29 else []),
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
            cwd=str(self.work) if mode == "silence" else None,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        return await self.read_relay_ready(
            label,
            process,
            "PUBLICATION_BOUND=",
            self.work / f"{label}.log",
        )

    async def start_scripted_relay(self, label, mode):
        process = await self.spawn(
            label,
            [
                sys.executable,
                "-u",
                str(self.here / "run-scripted-relay.py"),
                "--mode",
                mode,
            ],
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
        return await self.read_relay_ready(
            label,
            process,
            "SCRIPTED_BOUND=",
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

    async def monitor_app(self, command, required, cwd=None):
        app = await self.spawn(
            "app",
            command,
            cwd=None if cwd is None else str(cwd),
        )
        fault = self.fault_required_fixture
        if fault:
            labels = {
                "ordinary": "ordinary relay",
                "indexer": "indexer relay",
                "fallback": "fallback relay",
                "failure": "failure endpoint",
            }
            if "post-handshake close endpoint" in required:
                labels["post-close"] = "post-handshake close endpoint"
            if fault not in labels:
                raise RuntimeError(f"invalid --fault-required-fixture: {fault}")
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
        for required_label in required:
            if self.processes[required_label].returncode is not None:
                raise RuntimeError(
                    f"required fixture exited before the app completed: {required_label}"
                )

    def relay_executable(self):
        value = self.relay_bin
        if not value:
            raise RuntimeError("--relay-bin must name a declared fixture executable")
        if not os.path.isfile(value) or not os.access(value, os.X_OK):
            raise RuntimeError(f"--relay-bin is not an executable fixture input: {value}")
        return value

    def with_addresses(self, command, addresses):
        """The command with each `{name}` replaced by the profile's address of that name."""

        def fill(match):
            name = match.group(1)
            if name not in addresses:
                raise RuntimeError(
                    f"no `{{{name}}}` in profile {self.profile}; it has: "
                    + ", ".join(sorted(addresses))
                )
            return addresses[name]

        return [PLACEHOLDER.sub(fill, argument) for argument in command]

    async def run(self):
        profile = self.profile
        if profile in ("ordinary", "nip29"):
            binary = self.relay_executable()
            ordinary = await self.start_relay("ordinary relay", binary, nip29=profile == "nip29")
            indexer = await self.start_relay("indexer relay", binary)
            fallback = await self.start_relay("fallback relay", binary)
            failure = await self.start_failure_endpoint()
            required = ["ordinary relay", "indexer relay", "fallback relay", "failure endpoint"]
            addresses = {
                "relay": ordinary,
                "indexer": indexer,
                "fallback": fallback,
                "failure_indexer": failure,
            }
        elif profile == "feed":
            binary = self.relay_executable()
            ordinary = await self.start_relay("ordinary relay", binary)
            fallback = await self.start_relay("fallback relay", binary)
            offline = await self.start_failure_endpoint()
            closing = await self.start_scripted_relay("closing relay", "closed")
            reversed_ = await self.start_scripted_relay("reversed relay", "reversed")
            capped = await self.start_scripted_relay("capped relay", "capped")
            required = [
                "ordinary relay",
                "fallback relay",
                "failure endpoint",
                "closing relay",
                "reversed relay",
                "capped relay",
            ]
            addresses = {
                "relay": ordinary,
                "fallback": fallback,
                "offline": offline,
                "closing": closing,
                "reversed": reversed_,
                "capped": capped,
            }
        elif profile == "post-handshake-close":
            endpoint = await self.start_post_handshake_close_endpoint()
            required = ["post-handshake close endpoint"]
            addresses = {"failure": endpoint}
        elif profile == "publication-progress":
            binary = self.relay_executable()
            accept = await self.start_relay("accept relay", binary)
            refuse = await self.start_publication_relay("refuse relay", "refuse")
            silence = await self.start_publication_relay("silence relay", "silence")
            failure = await self.start_post_handshake_close_endpoint()
            indexer = await self.start_relay("indexer relay", binary)
            later = await self.start_relay("later relay", binary)
            required = [
                "accept relay",
                "refuse relay",
                "silence relay",
                "post-handshake close endpoint",
                "indexer relay",
                "later relay",
            ]
            addresses = {
                "accept": accept,
                "refuse": refuse,
                "silence": silence,
                "silence_receipt_socket": self.silence_receipt_socket,
                "failure": failure,
                "indexer": indexer,
                "later": later,
            }
        else:
            raise RuntimeError(f"unknown --profile: {profile}")
        if not self.app_command:
            raise RuntimeError("the app command is missing; give it after `--`")
        await self.monitor_app(
            self.with_addresses(self.app_command, addresses),
            required,
            self.work if profile == "publication-progress" else None,
        )

    @staticmethod
    def signal_group(process, sig):
        with contextlib.suppress(ProcessLookupError, PermissionError):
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
        """Report whether any live (non-zombie) process remains in the group.

        macOS answers killpg(group, 0) with EPERM for a group whose only members
        are zombies awaiting their reaper, so EPERM is resolved by scanning the
        process table instead of being read as survival.
        """
        try:
            os.killpg(group, 0)
        except ProcessLookupError:
            return False
        except PermissionError:
            listing = subprocess.run(
                ["ps", "-A", "-o", "pgid=,stat="],
                capture_output=True,
                text=True,
                check=True,
            ).stdout
            for line in listing.splitlines():
                fields = line.split()
                if len(fields) == 2 and fields[0] == str(group) and not fields[1].startswith("Z"):
                    return True
            return False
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
            _, pending = await asyncio.wait(pending, timeout=self.cleanup_seconds)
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

async def supervised(args):
    command = args.app
    if command[:1] == ["--"]:
        command = command[1:]
    launcher = Launcher(
        command,
        profile=args.profile,
        relay_bin=args.relay_bin,
        total_seconds=args.total_timeout,
        cleanup_seconds=args.cleanup_timeout,
        fault_required_fixture=args.fault_required_fixture,
    )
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
                f"complete fixture and app deadline exceeded {launcher.total_seconds:g} seconds",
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


async def serve_ordinary(args):
    """Own one relay for a command caller; share supervised readiness and cleanup."""
    launcher = Launcher([], relay_bin=args.relay_bin, total_seconds=args.ttl)
    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    for sig in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(sig, stop.set)

    async def run():
        address = await launcher.start_relay("ordinary relay", launcher.relay_executable(), nip29=args.nip29)
        print(json.dumps({"address": address, "pid": os.getpid()}), flush=True)
        # The starter's capture pipes must close while this owner continues running.
        with open(os.devnull, "rb") as input_file, (launcher.work / "owner.log").open("ab") as log:
            os.dup2(input_file.fileno(), 0)
            os.dup2(log.fileno(), 1)
            os.dup2(log.fileno(), 2)
        await launcher.processes["ordinary relay"].wait()

    work = asyncio.create_task(run())
    stopping = asyncio.create_task(stop.wait())
    status = 0
    try:
        done, _ = await asyncio.wait(
            [work, stopping], timeout=launcher.remaining(), return_when=asyncio.FIRST_COMPLETED
        )
        if work in done:
            await work
    except Exception as error:
        print(error, file=sys.stderr)
        status = 1
    finally:
        work.cancel()
        stopping.cancel()
        await asyncio.gather(work, stopping, return_exceptions=True)
        if not await launcher.cleanup():
            status = 1
    return status


def start_ordinary(args):
    owner = subprocess.Popen(
        [sys.executable, "-u", str(Path(__file__).resolve()), "--serve-ordinary",
         "--relay-bin", args.relay_bin, "--ttl", str(args.ttl)] + (["--nip29"] if args.nip29 else []),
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
        description="Run one E2E app against the shared disposable loopback fixtures. "
        "Each {name} in the app's arguments is replaced by the address of the profile's "
        "fixture of that name."
    )
    parser.add_argument(
        "--profile",
        default="ordinary",
        help="the fixture set to start (default: ordinary)",
    )
    parser.add_argument(
        "--relay-bin",
        help="the ordinary relay executable, which the profiles that start ordinary relays need",
    )
    parser.add_argument("--nip29", action="store_true", help="enforce NIP-29 for a standalone relay")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--start-ordinary", action="store_true",
                       help="return ready JSON for one detached, TTL-owned ordinary relay")
    modes.add_argument("--serve-ordinary", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--ttl", type=float, default=180.0,
                        help="absolute lifetime of a standalone ordinary relay (default: 180)")
    parser.add_argument(
        "--total-timeout",
        type=float,
        default=300.0,
        help="seconds the fixtures and the app may run in all (default: 300)",
    )
    parser.add_argument(
        "--cleanup-timeout",
        type=float,
        default=2.0,
        help="seconds an owned process group has to end before it is killed (default: 2)",
    )
    parser.add_argument(
        "--fault-required-fixture",
        help="terminate this fixture once the app starts: ordinary, indexer, fallback, "
        "failure or post-close",
    )
    parser.add_argument(
        "app",
        nargs=argparse.REMAINDER,
        help="app executable and arguments, separated from launcher arguments by --",
    )
    return parser.parse_args()


if __name__ == "__main__":
    arguments = parse_arguments()
    if arguments.start_ordinary:
        raise SystemExit(start_ordinary(arguments))
    if arguments.serve_ordinary:
        raise SystemExit(asyncio.run(serve_ordinary(arguments)))
    raise SystemExit(asyncio.run(supervised(arguments)))
