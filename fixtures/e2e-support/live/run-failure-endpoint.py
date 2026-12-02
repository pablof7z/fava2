#!/usr/bin/env python3
import socket
import sys

if len(sys.argv) != 2:
    raise SystemExit("usage: run-failure-endpoint.py PORT")

port = int(sys.argv[1])
with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", port))
    listener.listen()
    bound_port = listener.getsockname()[1]
    print(f"FAILURE_BOUND=ws://127.0.0.1:{bound_port}", flush=True)
    while True:
        connection, _ = listener.accept()
        with connection:
            try:
                connection.sendall(
                    b"HTTP/1.1 503 Service Unavailable\r\n"
                    b"Connection: close\r\n"
                    b"Content-Length: 0\r\n\r\n"
                )
            except OSError:
                # A client reset is the requested failure, not fixture failure.
                pass
