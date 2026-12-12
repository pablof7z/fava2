# relays-liveness

Self-contained end-to-end walkthrough of WebSocket liveness recovery, bounded dial timeouts, and
app-triggered connectivity checks across `fava-transport-websocket`, `fava-relay`,
`fava-relay-pools`, and `fava` against disposable loopback TCP/WebSocket relays (no external
network or wrapper required).

## Run

At a terminal, the script expands the live `$pool` (`PoolCard`) so you can watch relays transition
across `connected`, `retrying`, `connecting`, and `disconnected` in real time, then leaves you at
the prompt with the local relays still running:

```sh
tools/fava-repl examples/fava-repl/showcase/relays-liveness/relays-liveness.fava
```

Press `Option+Down` (`Alt+Down`) to focus the status bar, select `$pool`, and press `o` on any
relay row to open its `RelayCard`. `Ctrl-D` exits and cleans up every spawned relay process and
counter file via `hook!("on_exit", "pid_cleanup", <pid>)`.

To verify headlessly through Bazel (headless script test + live PTY terminal test):

```sh
tools/bazelw test //examples/fava-repl:fava_relay_scripts //examples/fava-repl:relays_liveness_terminal
```

## What it proves

1. **Responsive idle relay (`Ping` → `Pong`) and `TrafficLog` control-frame exclusion**:
   a subscribed relay reaches `Connected` with `eose == true`; calling `$fava.check_connections()`
   and `$relay.check_connection()` sends real WebSocket `Ping` frames, the relay answers `Pong`,
   the relay stays `Connected` on socket #1 with `eose == true`, and zero `Ping`/`Pong` frames
   appear in `TrafficLog` (while a real Nostr `EVENT` frame on the same socket is captured).
2. **Silent WebSocket recovery and missed-event catch-up** (reproduces
   `feedback/websocket-silent-connection.md`):
   the first `REQ`ing socket reaches `Connected` + `eose == true` and then silently drops every
   incoming frame (including `Ping`) while a separate client publishes a note to the same relay.
   Calling `$fava.check_connections()` sends a `Ping` immediately; when `10 s` passes with no
   `Pong`, `fava-transport-websocket` fails the socket, `fava-relay` resets `eose` to `false`,
   reconnects on socket #2, replays the existing `REQ`, regains `eose == true`, and delivers the
   missed note automatically without recreating the subscription.

   Note: without calling `check_connections()`, passive silent-socket recovery happens
   automatically after `30 s` idle + `10 s` `Pong` timeout = `40 s`. The showcase triggers the
   probe immediately with `$fava.check_connections()` so each statement stays comfortably under
   `fava-repl`'s `30 s` per-statement deadline.
3. **Wake cancels `Retrying` backoff immediately while `Disconnected` stays idle**:
   taking the network offline drives a subscribed relay into `Retrying` with escalating backoff
   while an unsubscribed pooled relay stays `Disconnected` (`0` TCP accepts). Restoring the
   network and calling `$fava.check_connections()` reconnects the `Retrying` relay immediately
   without waiting out the remaining backoff, while the `Disconnected` relay stays `Disconnected`
   with `0` dials.
4. **Bounded `20 s` dial timeout (`CONNECT_DEADLINE`)**:
   subscribing to a loopback TCP listener that accepts TCP and never writes an HTTP 101 upgrade
   holds `Connecting` until `CONNECT_DEADLINE` (~`20 s`), then fails cleanly into `Retrying` with
   `connect_error() == "WebSocket connect timed out"`.
