#!/usr/bin/env python3
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys


def resist():
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    signal.signal(signal.SIGINT, signal.SIG_IGN)


if len(sys.argv) != 4:
    raise SystemExit("usage: resistant-process-tree.py ROLE PORT PID_FILE")

role = sys.argv[1]
port = int(sys.argv[2])
pid_file = Path(sys.argv[3])
resist()
if role == "child":
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", port))
        listener.listen()
        with pid_file.open("a") as output:
            output.write(f"{os.getpid()} {listener.getsockname()[1]}\n")
        print(f"RESISTANT_READY={port}", flush=True)
        while True:
            signal.pause()
else:
    with pid_file.open("a") as output:
        output.write(f"{os.getpid()}\n")
    subprocess.Popen(
        [sys.executable, __file__, "child", str(port), str(pid_file)],
        start_new_session=False,
        close_fds=False,
    )
    while True:
        signal.pause()
