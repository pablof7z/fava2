# relay-pool-states

The relay pool walks through every connection state, and the status bar chip counts them:
`● connected`, `◌ connecting`, `✕ retrying`, `○ disconnected`. The script builds its own `$fava`,
binds `$pool` (the chip), and drives two public relays and one unreachable address through the
states.

It needs the public internet for `wss://relay.primal.net` and `wss://relay.damus.io`. The
unreachable relay is `ws://127.0.0.1:9`, which refuses connections. The module that gives the REPL
the pool and relay cards, with the Rust an app writes, is
[`fava_relay`](../../modules/fava_relay/README.md).

## How it works

The pool creates a `Relay` the first time a URL is used and connects it only while it has work: a
subscription or a publication holds it open. A failed connection attempt is retried while work
remains (`Retrying`, with the error kept in `connect_error`). When the last holder is dropped the
relay rests (`Disconnected`), stops retrying, and reconnects when asked again. The chip is a count
of those states over `fava.pool().relays()`.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- "$PWD/examples/fava-repl/showcase/relay-pool-states/relay-pool-states.fava"
```

Run from the repository root. `--` separates Bazel's arguments from the REPL's; the file path is
absolute because Bazel runs the binary from its runfiles directory. Add `-c /dev/null` after `--`
to skip your init file.

At a terminal the statements run as if you typed them: each is echoed after the prompt, the chip
and cards are drawn, and you stay at the prompt when the file ends. Piped (`| cat`) or redirected,
the same file runs as a script: each statement is echoed as `> line` and its result printed as JSON.

## What you see

Each `wait!` holds the script until the state it names is reached, so the chip stays on screen
long enough to read.

| Step | Statement | Status bar |
| --- | --- | --- |
| 1 | `$pool = $fava.pool().relays()` | `no relays` |
| 2 | subscribe on `relay.primal.net`, then wait for `Connected` | `◌ 1`, then `● 1` |
| 3 | subscribe on `relay.damus.io`, then wait for `Connected` | `● 2` |
| 4 | subscribe on `ws://127.0.0.1:9`, then wait for `Retrying` | `● 2 ✕ 1`; the failed attempt is retried while the subscription lives |
| 5 | `connect_error()` of the unreachable relay | `IO error: Connection refused` (the number is the OS's) |
| 6 | `drop($primal)`, then wait for `Disconnected` | `● 1 ✕ 1 ○ 1`: no work left on that relay, so it rests |
| 7 | `drop($dead)`, then wait for `Disconnected` | `● 1 ○ 2`: the unreachable relay stops retrying |
| 8 | subscribe on `relay.primal.net` again | `● 1 ◌ 1 ○ 1`, then `● 2 ○ 1`: a rested relay reconnects when asked |

Press Option+Down to move into the status bar and Enter on `$pool` to open its card: a row per
relay with its state, REQ count and, for the unreachable one, the connection error. Press `o` on a
row to open that relay's own card.

The last statement prints the pool as data. Each relay has `"connection"`, one of `"Disconnected"`,
`"Connecting"`, `"Connected"`, `"Retrying"`, its `"connect_error"` (kept after the relay rests)
and its REQs.

The states are `Relay::connection()` ([Relays](../../../../docs/specs/relays.md) A51); the chip is
[e2e-apps](../../../../docs/specs/e2e-apps.md) A101.
