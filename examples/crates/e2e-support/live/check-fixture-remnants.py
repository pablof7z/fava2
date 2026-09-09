#!/usr/bin/env python3
"""Inspect recorded fixture remnants without probing ports or killing processes."""

import argparse
import json
from pathlib import Path
import subprocess


def process_identity(pid):
    completed = subprocess.run(
        ["ps", "-p", str(pid), "-o", "pid=", "-o", "pgid=", "-o", "command="],
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        check=False,
    )
    fields = completed.stdout.strip().split(None, 2)
    if completed.returncode or len(fields) != 3:
        return None
    return int(fields[0]), int(fields[1]), fields[2]


def inspect(record_path, root):
    try:
        record = json.loads(record_path.read_text(encoding="utf-8"))
        work = Path(record["work"]).resolve()
        processes = record["processes"]
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"record={record_path} ownership=unknown reason={error}")
        return
    if work.parent != root or not work.name.startswith("fava2-e2e-run."):
        print(f"record={record_path} ownership=unknown reason=record-work-mismatch")
        return
    for label, expected in processes.items():
        identity = process_identity(expected["pid"])
        if identity is None:
            print(f"record={record_path} label={label} state=exited")
            continue
        pid, group, command = identity
        executable = expected.get("executable")
        if pid != expected.get("pid") or group != expected.get("process_group") or executable not in command:
            print(f"record={record_path} label={label} ownership=unknown reason=pid-identity-mismatch")
            continue
        print(f"record={record_path} label={label} state=owned-live action=none")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", required=True, type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    records = sorted(root.glob("fava2-e2e-run.*.identity.json"))
    if not records:
        print("recorded_remnants=0 unrecorded_ownership=unknown")
        return
    for record in records:
        inspect(record, root)


if __name__ == "__main__":
    main()
