#!/usr/bin/env python3
"""Drive the interactive blossom-client showcase through a real fava-repl PTY."""

import argparse
import hashlib
import os
from pathlib import Path
import tempfile
import time

from terminal_pty import Terminal

OWNER = f"{1:064x}"
OWNER_PROMPT = "79be667ef9dc…> "


def exercise(binary, showcase):
    with tempfile.TemporaryDirectory() as scratch:
        directory = Path(scratch)
        init = directory / "blossom-init.fava"
        init.write_text(f'$blossom_signer = LocalSigner::try_from("{OWNER}")\n')

        payload = b"hello from blossom-client PTY test!\nline two.\n"
        expected_sha256 = hashlib.sha256(payload).hexdigest()
        source_file = directory / "upload-sample.txt"
        source_file.write_bytes(payload)
        dest_file = directory / "downloaded-sample.txt"

        with Terminal(binary, directory, ["-c", str(init), showcase]) as terminal:
            terminal.expect(
                ("Blossom Media Client", "Type /help to see available commands.", OWNER_PROMPT),
                timeout=20,
            )

            # /help shows all 8 flat single-purpose Blossom commands with descriptions.
            terminal.command(
                "/help",
                "/blobs", "List blobs on the active server for you or a pubkey",
                "/delete", "Delete a blob by sha256 from the active server",
                "/download", "Download a blob by URL or sha256 to a local file",
                "/server", "Switch the active Blossom server for uploads and listing",
                "/server-add", "Add a server URL to your kind 10063 server list",
                "/server-remove", "Remove a server URL from your kind 10063 server list",
                "/servers", "Show your active server and kind 10063 server list",
                "/upload", "Upload a local file to the active Blossom server",
                OWNER_PROMPT,
            )

            # Usage checks for missing arguments.
            terminal.command("/server", "Usage: /server <url>", OWNER_PROMPT)
            terminal.command("/server-add", "Usage: /server-add <url>", OWNER_PROMPT)
            terminal.command("/upload", "Usage: /upload <file-path> [content-type]", OWNER_PROMPT)
            terminal.command(
                "/download", "Usage: /download <url-or-sha256> <dest-path> [author]", OWNER_PROMPT
            )
            terminal.command("/delete", "Usage: /delete <sha256>", OWNER_PROMPT)

            # /servers shows initial kind 10063 list with 1 primary server (no JSON dump).
            terminal.command(
                "/servers",
                "Active server:",
                "Blossom servers · 1 server",
                "#1", "http://127.0.0.1:", "primary",
                OWNER_PROMPT,
            )

            # /server-add updates kind 10063 list and live view updates.
            backup_url = "https://cdn.example.com"
            terminal.command(
                f"/server-add {backup_url}",
                f"Publishing server list with {backup_url}",
                f"Added {backup_url} to your kind 10063 server list",
                OWNER_PROMPT,
            )
            terminal.line(
                'wait!($servers.snapshot().servers().count == 2)\rprint!("Server count: 2")',
                ("Server count: 2", OWNER_PROMPT),
            )
            terminal.command(
                "/servers",
                "Blossom servers · 2 servers",
                "#2", backup_url,
                OWNER_PROMPT,
            )

            # Wait >1s so the replaceable kind-10063 timestamp strictly advances before removal.
            time.sleep(1.1)
            terminal.command(
                f"/server-remove {backup_url}",
                f"Publishing server list without {backup_url}",
                f"Removed {backup_url} from your kind 10063 server list",
                OWNER_PROMPT,
            )
            terminal.line(
                'wait!($servers.snapshot().servers().count == 1)\rprint!("Server count: 1")',
                ("Server count: 1", OWNER_PROMPT),
            )

            # /upload streams the file and displays a colored Blob card (no JSON dump).
            terminal.command(
                f"/upload {source_file} text/plain",
                f"Uploading {source_file}",
                f"Blob · {len(payload)} B · text/plain",
                expected_sha256,
                OWNER_PROMPT,
            )

            # /blobs displays a colored Blossom blobs card (no JSON dump).
            terminal.command(
                "/blobs",
                "Blossom blobs · 1 blob on 127.0.0.1:",
                f"{len(payload)} B",
                "text/plain",
                OWNER_PROMPT,
            )

            # /download streams by sha256 using kind-10063 resolution and matches byte-for-byte.
            terminal.command(
                f"/download {expected_sha256} {dest_file}",
                f"Downloading {expected_sha256}",
                f"Saved {len(payload)} bytes to {dest_file}",
                OWNER_PROMPT,
            )
            assert dest_file.read_bytes() == payload, "downloaded bytes did not match uploaded file"

            # /delete removes the blob, and /blobs confirms 0 blobs remain.
            terminal.command(
                f"/delete {expected_sha256}",
                f"Deleting {expected_sha256}",
                f"Deleted {expected_sha256}",
                OWNER_PROMPT,
            )
            terminal.command(
                "/blobs",
                "Blossom blobs · 0 blobs on 127.0.0.1:",
                "No blobs listed on this server",
                OWNER_PROMPT,
            )

            terminal.exit_normally()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=os.path.abspath)
    parser.add_argument("showcase", type=os.path.abspath)
    args = parser.parse_args()
    exercise(args.binary, args.showcase)


if __name__ == "__main__":
    main()
