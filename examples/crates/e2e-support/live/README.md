# Shared E2E fixtures

`run-supervised.py` is the only launcher for runnable examples. `ordinary`
starts ordinary, indexer, fallback, and continuously-bound failure fixtures;
`auth-accept`, `auth-decline`, `auth-refuse`, `auth-silence`, and `auth-stale`
start one real NIP-42 relay profile. `ordinary-auth-*` combines ordinary
fixtures with one AUTH relay, while `auth-matrix` injects accept, mandatory
audited-decline, reject, restricted, and stale/reconnect URLs. The standalone
raw `auth-silence` profile remains available. Pass the application executable
after `--`; it must use the
injected `FAVA_E2E_*_URL` values and perform its own scenario through public
Fava APIs.

`post-handshake-close` starts only the publication-progress transport fault and
injects `FAVA_E2E_FAILURE_URL` plus its explicit
`FAVA_E2E_POST_HANDSHAKE_CLOSE_URL` alias. It is intentionally not an ordinary
profile and does not claim to satisfy that app's other relay or durable-store
requirements.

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

`ordinary` requires the declared `FAVA_E2E_ORDINARY_RELAY_BIN`; every AUTH
profile requires the declared `FAVA_E2E_NIP01_WIRE_BIN`. The launcher never
downloads or compiles a fixture during test execution. Cargo integration tests
invoke the runner with their `CARGO_BIN_EXE_*` value. Bazel tests pass fixture
executables from runfiles. The launcher
uses process groups, ownership-descriptor closure, bounded cancellation, and
event-loop descriptor readiness; callers must not launch detached children or
close the inherited ownership descriptor. Cleanup always sends TERM then KILL
to every owned group. It deletes an ownership record only after descriptor EOF,
all tracked leaders have exited, and a post-KILL group-existence check confirms
each owned group is gone; descriptor EOF alone is not process termination.

AUTH is a shared real protocol fixture: it verifies every supplied AUTH event
through the declared Rust verifier and its verifier subprocess retains the
launcher ownership descriptor. Croissant remains unavailable: no verified
binary, compatibility contract, or inherited environment contract exists in
this checkout. Ordinary-relay acknowledgements and injected group metadata do
not prove group management.

`simple-groups` starts two independently keyed, post-bind Verse
`groups_relay` processes when the caller supplies the explicitly prepared
`FAVA_E2E_GROUP_RELAY_BIN`, as well as the ordinary relay and NIP-01 helper.
It verifies each relay's actual endpoint, matching NIP-42 URL, and NIP-11
`self` before it starts the app. Its third qualification endpoint remains the
separate permissive ordinary relay with the acknowledged `enable-self` control
socket. That Unix socket has a short relative pathname inside the owned
fixture working directory, avoiding Darwin's absolute-path limit without a
host-global control path. NIP-29 management is proved only by a passing real
app run against the declared prepared executable, never by fixture startup.

The `stale` profile is a physical reconnect contract, not an injected policy
result: its first connection rejects the request and closes before AUTH; its
replacement receives challenge A, then challenge B and `OK(A)` after AUTH A.
The client ignores B (a new challenge only replaces the stored text), and
`OK(A)` settles AUTH A. The client must then send the exact rejected `REQ`
again before the relay emits `EOSE`. A second AUTH fails the fixture. Consumers
of this profile answer two stale-flow prompts: one on the first connection,
one on the replacement.

`ordinary-auth-decline` is different from `auth-decline`: it is an audited
no-AUTH profile for the publishing example. It requires exactly three
challenged connections to close and rejects the entire supervised run if any
`AUTH` reaches the relay. The audit arrives through an inherited descriptor and
the launcher waits for it through its event loop; it has no timer polling.
`auth-matrix` separately requires `FAVA_E2E_AUTH_DECLINE_URL` and accepts its
foreign-author case only after exactly one audited open/close pair with zero
AUTH frames.

For publication-progress, `FAVA_E2E_SILENCE_RECEIPT_SOCKET` is an owned Unix
socket in the disposable fixture directory. The silence relay writes the exact
event id only after it has received the app's actual WebSocket `EVENT`, then
sends no Nostr acknowledgement. The app must verify that receipt before making
its bounded silence observation; a local `Waiting` snapshot alone is not
receipt proof.

The publication-progress profile gives the app `FAVA_E2E_ACCEPT_URL`,
`FAVA_E2E_REFUSE_URL`, `FAVA_E2E_SILENCE_URL`, `FAVA_E2E_FAILURE_URL`,
`FAVA_E2E_INDEXER_URL`, `FAVA_E2E_LATER_URL` and the receipt socket, all disposable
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
`//:verse-groups-relay` supplies the pinned group relay, and
`//examples/crates/e2e-support:nip01-wire` supplies the wire verifier.

prepare these executables with `tools/bazelw build` before running Cargo
scenarios. resolve each label with `tools/bazelw cquery --output=files` and
export its absolute executable path as `FAVA_E2E_ORDINARY_RELAY_BIN`,
`FAVA_E2E_GROUP_RELAY_BIN`, or `FAVA_E2E_NIP01_WIRE_BIN`, respectively.
Cargo's `fava-e2e-relay-fixture` package carries dependencies; it is not a
relay executable. Bazel app tests already declare and resolve their required
executable runfiles. the runner refuses missing required inputs before
fixture startup; it does not search caches or prepare replacements.
