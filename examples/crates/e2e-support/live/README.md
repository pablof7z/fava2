# Shared E2E fixtures

`run-supervised.py [--profile <name>] [--relay-bin <path>] -- <app> <args>...` runs a whole app
with its fixtures. `--profile` names the fixtures to start (default `ordinary`); `--relay-bin`
is the ordinary relay executable the profiles with ordinary relays need. The launcher knows
nothing of the app: it starts the profile's fixtures, replaces each `{name}` in the application's
arguments with the address of the fixture of that name, and runs the application, which performs
its own scenario through public fava APIs. A `{name}` the profile does not have is an error naming
the ones it has. Other flags: `--total-timeout <seconds>` (default 300), `--cleanup-timeout
<seconds>` (default 2) and `--fault-required-fixture <name>`, which terminates one fixture to check
that the launcher notices.

`run-supervised.py --start-ordinary --relay-bin <path> [--ttl <seconds>]` starts just one ordinary
relay and returns JSON `{ "address": "ws://127.0.0.1:<port>", "pid": <owner-pid> }` after the
actual bind. The detached owner uses this launcher's existing readiness and cleanup. It owns the
child relay and temporary config/database until SIGTERM or the absolute TTL (default 180 seconds),
whichever comes first. The TTL includes startup and healthy client sessions. The starter closes its
capture pipes while the owner remains alive. `run!("relays/ordinary")` composes this starter with
`hook!("on_exit", "pid_cleanup", <owner-pid>)`; normal `fava-repl` launch supplies the declared
relay and support runfiles. It needs no outer fixture profile.

The names are the profile's fixtures in lowercase. `ordinary` starts ordinary, indexer, fallback,
and continuously-bound failure fixtures: `{relay}`, `{indexer}`, `{fallback}` and
`{failure_indexer}`.

`post-handshake-close` starts only the publication-progress transport fault and
fills `{failure}`. It is intentionally not an ordinary
profile and does not claim to satisfy that app's other relay or durable-store
requirements.

`feed` starts two ordinary relays (`{relay}`, `{fallback}`), the
unreachable endpoint (`{offline}`) and three `run-scripted-relay.py` relays that keep
the events they are given and misbehave in one way: `{closing}` answers every REQ with
`CLOSED`, `{reversed}` sends events oldest first, `{capped}` returns at most
two events per filter. They send nothing to a REQ after its `EOSE`.

Each relay binds `127.0.0.1:0` and reports its actual bound endpoint before
the app starts. Concurrent scenarios therefore neither share fixed ports nor
probe candidate listeners. `FAVA_E2E_RELAY_PORT` remains only for focused
fixture checks.

The ordinary profile's failure endpoint also binds `127.0.0.1:0`; it remains
the explorer's continuously bound HTTP-503 discovery fault. The separate
post-handshake-close endpoint is reserved for profiles that require a real
WebSocket upgrade, one real masked Nostr `EVENT`, then a WebSocket close
without a Nostr `OK`; it is not a
substitute for the HTTP discovery failure.

The profiles with ordinary relays require the declared `--relay-bin`. The launcher never
downloads or compiles a fixture during test execution. Bazel tests pass fixture
executables from runfiles. The launcher
uses process groups, ownership-descriptor closure, bounded cancellation, and
event-loop descriptor readiness; callers must not launch detached children or
close the inherited ownership descriptor. Cleanup always sends TERM then KILL
to every owned group. It deletes an ownership record only after descriptor EOF,
all tracked leaders have exited, and a post-KILL group-existence check confirms
each owned group is gone; descriptor EOF alone is not process termination.

For publication-progress, `{silence_receipt_socket}` is an owned Unix
socket in the disposable fixture directory. The silence relay writes the exact
event id only after it has received the app's actual WebSocket `EVENT`, then
sends no Nostr acknowledgement. The app must verify that receipt before making
its bounded silence observation; a local `Waiting` snapshot alone is not
receipt proof.

The publication-progress profile fills `{accept}`, `{refuse}`, `{silence}`, `{failure}`,
`{indexer}`, `{later}` and `{silence_receipt_socket}` (the receipt socket), all disposable
loopback endpoints. The accept relay returns matching `OK true` and the refuse relay
matching `OK false` ("refused by owned fixture") for every event. The silence relay
completes the handshake, consumes its `EVENT`, emits no response and stays connected
beyond 750 ms; after that exact `EVENT` it writes the event's 64-character lowercase hex
id and a newline to the receipt socket, which is fixture observation only, never a relay
`OK`. The failure relay accepts every connection, completes the handshake, consumes one
`EVENT`, then closes without `OK`, and closes a connection that sends no `EVENT` only
after two seconds; an HTTP 503 connect refusal is not equivalent. The indexer and the
later relay accept every event.

Every launch records its own temporary directory, process-group leader PID,
and executable identity beside that directory. `check-fixture-remnants.py`
accepts an explicit parent directory and reports only recorded identities; it
does not probe ports, signal processes, or infer ownership from a reused PID.
An absent record is reported as unknown ownership, not as a clean machine.

the pinned ordinary relay is declared as `//:nostr-rs-relay`. its reviewed
patch uses `Server::try_bind`, writes `BOUND:<actual socket address>` to
`FAVA_E2E_READY_FIFO` after binding, and reports bind errors through that FIFO.

For a manual REPL scenario, run from the repository root:

```sh
tools/bazelw run //examples/fava-repl:with-relay -- ordinary --var 'relay={relay}'
```

The first argument selects the existing fixture profile (`ordinary`, `feed` or
`publication-progress`); the remaining arguments go to the REPL. This target supplies the built
relay, REPL and supervisor as runfiles. The standalone `fava-e2e-relay-fixture` package carries
dependency metadata; it is not a relay executable. The runner refuses missing required inputs before
fixture startup; it does not search caches or prepare replacements.
