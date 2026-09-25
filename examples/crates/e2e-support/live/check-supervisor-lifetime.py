#!/usr/bin/env python3
import asyncio
import contextlib
import importlib.util
import json
import os
from pathlib import Path
import selectors
import signal
import socket
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
LAUNCHER = HERE / "run-supervised.py"
RESISTANT = HERE / "resistant-process-tree.py"


async def read_pipe(reader, size):
    loop = asyncio.get_running_loop()
    ready = loop.create_future()
    os.set_blocking(reader, False)

    def readable():
        try:
            data = os.read(reader, size)
        except BlockingIOError:
            return
        if not ready.done():
            ready.set_result(data)

    loop.add_reader(reader, readable)
    try:
        return await ready
    finally:
        loop.remove_reader(reader)


def assert_ports_free(ports):
    listeners = []
    try:
        for port in ports:
            listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            listener.bind(("127.0.0.1", port))
            listeners.append(listener)
    finally:
        for listener in listeners:
            listener.close()


def assert_pids_gone(path):
    for row in path.read_text().splitlines():
        try:
            os.kill(int(row.split()[0]), 0)
        except ProcessLookupError:
            continue
        raise RuntimeError(f"owned resistant process survived: {row}")


async def spawn_cancellation_ordering(work):
    spec = importlib.util.spec_from_file_location("spawn_launcher_under_test", HERE / "run-supervised.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    launcher = module.Launcher([])
    port = 0
    pids = work / "spawn-cancellation.pids"
    created = asyncio.Event()
    release = asyncio.Event()
    holder = {}
    original_create = module.asyncio.create_subprocess_exec

    async def delayed_create(*args, **kwargs):
        process = await original_create(*args, **kwargs)
        holder["process"] = process
        created.set()
        await release.wait()
        return process

    module.asyncio.create_subprocess_exec = delayed_create
    spawn = asyncio.create_task(
        launcher.spawn(
            "cancelled-spawn",
            [sys.executable, str(RESISTANT), "parent", str(port), str(pids)],
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
        )
    )
    try:
        await asyncio.wait_for(created.wait(), 3)
        line = await asyncio.wait_for(holder["process"].stdout.readline(), 3)
        if not line.decode().startswith("RESISTANT_READY="):
            raise RuntimeError("spawn cancellation witness did not become ready")
        bound_port = int(line.decode().split("=", 1)[1])
        spawn.cancel()
        await asyncio.sleep(0)
        if spawn.done():
            raise RuntimeError("spawn cancellation escaped before registration settled")
        release.set()
        with contextlib.suppress(asyncio.CancelledError):
            await asyncio.wait_for(spawn, 3)
        if launcher.groups.get("cancelled-spawn") != holder["process"].pid:
            raise RuntimeError("cancelled spawn was not registered before cleanup")
        await launcher.cleanup()
        assert_pids_gone(pids)
        assert_ports_free([bound_port])
        print("spawn-cancellation ordering cleanup: passed")
    finally:
        module.asyncio.create_subprocess_exec = original_create
        release.set()
        spawn.cancel()
        await asyncio.gather(spawn, return_exceptions=True)
        await launcher.cleanup()


async def unclosed_descriptor_timeout():
    spec = importlib.util.spec_from_file_location("bounded_launcher_under_test", HERE / "run-supervised.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.CLEANUP_SECONDS = 0.1
    launcher = module.Launcher([])
    reader, writer = os.pipe()
    launcher.group_readers["held-descriptor"] = reader
    started = time.monotonic()
    try:
        observed = await launcher.cleanup()
        elapsed = time.monotonic() - started
        if observed or elapsed > 2:
            raise RuntimeError("unclosed descriptor cleanup was not bounded")
        print(f"unclosed-descriptor timeout: passed elapsed={elapsed:.2f}s")
    finally:
        os.close(writer)
        if not await launcher.cleanup():
            raise RuntimeError("descriptor cleanup did not complete after its writer closed")


async def exited_leader_cleanup():
    spec = importlib.util.spec_from_file_location("launcher_under_test", HERE / "run-supervised.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    launcher = module.Launcher([])
    reader, writer = os.pipe()
    process = None
    child = """import json, os, signal, socket, sys
fd = int(sys.argv[1])
if os.fork():
    os._exit(0)
signal.signal(signal.SIGTERM, signal.SIG_IGN)
listener = socket.socket()
listener.bind(('127.0.0.1', 0))
listener.listen()
os.write(fd, json.dumps({'pid': os.getpid(), 'port': listener.getsockname()[1]}).encode())
while True:
    signal.pause()
"""
    try:
        process = await launcher.spawn(
            "exited-leader",
            [sys.executable, "-c", child, str(writer)],
            pass_fds=(writer,),
            stdout=asyncio.subprocess.DEVNULL,
        )
        os.close(writer)
        writer = None
        ready = json.loads(await asyncio.wait_for(read_pipe(reader, 1024), 3))
        await asyncio.wait_for(process.wait(), 3)
        if process.returncode != 0:
            raise RuntimeError("exited group leader did not exit successfully")
        await launcher.cleanup()
        assert_ports_free([ready["port"]])
        try:
            os.kill(ready["pid"], 0)
        except ProcessLookupError:
            pass
        else:
            raise RuntimeError("descendant survived its exited group leader")
        print("exited-leader group cleanup: passed")
    finally:
        if process is not None:
            with contextlib.suppress(ProcessLookupError, PermissionError):
                os.killpg(process.pid, signal.SIGKILL)
            await asyncio.wait_for(read_pipe(reader, 1), 3)
        if writer is not None:
            os.close(writer)
        os.close(reader)
        await launcher.cleanup()


async def distinct_failure_protocols():
    spec = importlib.util.spec_from_file_location("failure_protocols_under_test", HERE / "run-supervised.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    launcher = module.Launcher([])
    try:
        discovery = await launcher.start_failure_endpoint()
        stopped = await launcher.start_post_handshake_close_endpoint()
        if discovery == stopped:
            raise RuntimeError("distinct failure fixtures reused one endpoint")
        if not await launcher.cleanup():
            raise RuntimeError("failure fixture cleanup did not observe descriptor closure")
        print("distinct discovery-503 and post-handshake-close fixtures: passed")
    finally:
        await launcher.cleanup()


def undeclared_fixture_is_rejected():
    environment = os.environ.copy()
    environment.pop("FAVA_E2E_ORDINARY_RELAY_BIN", None)
    result = subprocess.run(
        [sys.executable, str(LAUNCHER), "--", sys.executable, "-c", "pass"],
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=3,
        check=False,
    )
    if result.returncode != 1 or "FAVA_E2E_ORDINARY_RELAY_BIN must name" not in result.stdout:
        raise RuntimeError(f"undeclared fixture was not rejected\n{result.stdout}")
    print("undeclared fixture input: rejected")


def terminal_cancellation(work, relay_binary):
    control_port = 0
    pids = work / "app.pids"
    environment = os.environ.copy()
    environment.update(
        FAVA_E2E_CLEANUP_TIMEOUT_SECONDS="0.5",
        FAVA_E2E_TEST_APP_COMMAND_JSON=json.dumps(
            [sys.executable, str(RESISTANT), "parent", str(control_port), str(pids)]
        ),
    )
    process = subprocess.Popen(
        [sys.executable, str(LAUNCHER)],
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    selector = selectors.DefaultSelector()
    selector.register(process.stdout, selectors.EVENT_READ)
    deadline = time.monotonic() + 20
    output = []
    ready = False
    while time.monotonic() < deadline:
        events = selector.select(deadline - time.monotonic())
        if not events:
            break
        line = process.stdout.readline()
        if not line:
            break
        output.append(line)
        if line.startswith("RESISTANT_READY="):
            ready = True
            break
    if not ready:
        process.send_signal(signal.SIGTERM)
        remainder, _ = process.communicate(timeout=5)
        output.append(remainder)
        raise RuntimeError("resistant app did not start\n" + "".join(output))
    process.send_signal(signal.SIGTERM)
    remainder, _ = process.communicate(timeout=5)
    output.append(remainder)
    if process.returncode != 143:
        raise RuntimeError(
            f"terminal cancellation returned {process.returncode}\n{''.join(output)}"
        )
    if len(pids.read_text().splitlines()) != 2:
        raise RuntimeError("resistant app tree did not start")
    assert_pids_gone(pids)
    bound_port = int(next(line for line in output if line.startswith("RESISTANT_READY=")).split("=", 1)[1])
    assert_ports_free([bound_port])
    print("terminal group cleanup: passed")


def main():
    with tempfile.TemporaryDirectory(prefix="fava2-supervisor-check.") as directory:
        work = Path(directory)
        undeclared_fixture_is_rejected()
        asyncio.run(spawn_cancellation_ordering(work))
        asyncio.run(unclosed_descriptor_timeout())
        asyncio.run(exited_leader_cleanup())
        asyncio.run(distinct_failure_protocols())
        relay_binary = os.environ.get("FAVA_E2E_ORDINARY_RELAY_BIN")
        if not relay_binary:
            raise RuntimeError("FAVA_E2E_ORDINARY_RELAY_BIN is required for terminal cleanup")
        terminal_cancellation(work, relay_binary)


if __name__ == "__main__":
    main()
