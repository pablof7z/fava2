"""Run the iPhone UI tests while an independent nak client reads and posts."""

import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import selectors
import signal
import subprocess
import time
import uuid


def wait_for_message(reader, tests, text, timeout):
    deadline = time.monotonic() + timeout
    with selectors.DefaultSelector() as selector:
        selector.register(reader.stdout, selectors.EVENT_READ)
        pending = b""
        while time.monotonic() < deadline and tests.poll() is None:
            if not selector.select(timeout=1):
                continue
            chunk = os.read(reader.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError("nak closed its live subscription")
            pending += chunk
            while b"\n" in pending:
                line, pending = pending.split(b"\n", 1)
                event = json.loads(line)
                if event["content"] == text:
                    return event
    raise RuntimeError("nak did not receive the iPhone message while the UI test was running")


def stop(process):
    if process.poll() is not None:
        return
    os.killpg(process.pid, signal.SIGTERM)
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--simulator-id", required=True)
    parser.add_argument("--evidence-dir", type=Path, required=True)
    args = parser.parse_args()
    args.evidence_dir.mkdir(parents=True, exist_ok=True)

    required = [
        "FAVA_GROUP_RELAY",
        "FAVA_GROUP_ID",
        "FAVA_GROUP_TITLE",
        "FAVA_GROUP_SEED",
        "FAVA_GROUP_SIGNER",
        "FAVA_GROUP_PUBKEY",
        "FAVA_GROUP_OUTSIDER_SIGNER",
    ]
    env = {name: os.environ[name] for name in required}
    for name in ("FAVA_GROUP_SIGNER", "FAVA_GROUP_OUTSIDER_SIGNER"):
        if not env[name].startswith("nsec1"):
            parser.error(f"{name} requires an nsec key")
    for name in ("FAVA_GROUP_INVITE", "FAVA_GROUP_MEMBERSHIP_REFUSAL"):
        if name in os.environ:
            env[name] = os.environ[name]
    nak_signer = os.environ["FAVA_GROUP_NAK_SIGNER"]
    proof = uuid.uuid4().hex[:12]
    env["FAVA_GROUP_PROOF_TAG"] = proof
    project = Path(__file__).with_name("FavaGroups.xcodeproj").resolve()
    tests_config = {
        "projectPath": str(project),
        "scheme": "FavaGroups",
        "simulatorId": args.simulator_id,
        "testRunnerEnv": env,
    }
    relay = env["FAVA_GROUP_RELAY"]
    group = env["FAVA_GROUP_ID"]
    reader_command = [
        "nak", "req", "--stream", "-k", "9", "-h", group,
        "-a", env["FAVA_GROUP_PUBKEY"], "--since", str(int(time.time())), relay,
    ]
    result_path = args.evidence_dir / "xcode-result.json"
    with ExitStack() as processes, result_path.open("w") as result:
        reader = subprocess.Popen(
            reader_command, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL, start_new_session=True,
        )
        processes.callback(stop, reader)
        tests = subprocess.Popen(
            ["xcodebuildmcp", "simulator", "test", "--output", "json", "--json", json.dumps(tests_config)],
            stdout=result,
            start_new_session=True,
        )
        processes.callback(stop, tests)
        try:
            message = wait_for_message(reader, tests, f"iPhone proof {proof}", timeout=240)
            if message["kind"] != 9 or message["pubkey"] != env["FAVA_GROUP_PUBKEY"]:
                raise RuntimeError("The relay returned a message outside the iPhone filter")
            if ["h", group] not in message["tags"]:
                raise RuntimeError("The iPhone message lacks the group tag")
            (args.evidence_dir / "iphone-event.json").write_text(json.dumps(message, indent=2) + "\n")
            print(f"nak read iPhone event {message['id']}", flush=True)

            signed = subprocess.check_output(
                ["nak", "event", "-k", "9", "-h", group, "-c", f"nak proof {proof}", relay],
                env={**os.environ, "NOSTR_SECRET_KEY": nak_signer},
                stdin=subprocess.DEVNULL,
                timeout=25,
            )
            message = json.loads(signed)
            if message["pubkey"] == env["FAVA_GROUP_PUBKEY"]:
                raise RuntimeError("The nak signer must differ from the iPhone signer")
            received = subprocess.check_output(
                ["nak", "req", "-i", message["id"], relay],
                stdin=subprocess.DEVNULL,
                timeout=25,
            )
            if json.loads(received) != message:
                raise RuntimeError("The relay did not return the event signed by nak")
            (args.evidence_dir / "nak-event.json").write_bytes(received)
            print(f"nak published and independently fetched event {message['id']}", flush=True)
        finally:
            stop(reader)
            print(f"UI test output is in {result.name}", flush=True)
        code = tests.wait(timeout=120)
        if code:
            raise SystemExit(code)
    result = json.loads(result_path.read_text())
    counts = result["data"]["summary"]["counts"]
    if result["didError"] or counts != {"passed": 4, "failed": 0, "skipped": 0}:
        raise RuntimeError(f"The proof requires all four UI tests to pass, got {counts}")
    outsider_key = subprocess.check_output(
        ["nak", "key", "public"], input=env["FAVA_GROUP_OUTSIDER_SIGNER"], text=True, timeout=10,
    ).strip()
    joined_events = subprocess.check_output(
        ["nak", "req", "-k", "9", "-h", group, "-a", outsider_key, relay],
        stdin=subprocess.DEVNULL,
        timeout=25,
    )
    content = {json.loads(event)["content"] for event in joined_events.splitlines()}
    if f"Member proof {proof}" not in content or f"Nonmember proof {proof}" in content:
        raise RuntimeError("nak could not confirm membership enforcement in the stored events")
    (args.evidence_dir / "joined-member-events.jsonl").write_bytes(joined_events)
    print("nak fetched the post sent after joining and found no refused post", flush=True)


if __name__ == "__main__":
    main()
