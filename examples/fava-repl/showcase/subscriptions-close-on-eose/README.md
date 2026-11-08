# subscriptions-close-on-eose

`.close_on_eose()` ends each relay's request at that relay's `EOSE`, and the live traffic cards
show it: `REQ`, `EVENT`, `EOSE`, then `CLOSE`, on each relay separately, while an ordinary
subscription's `REQ` on the same relays stays open. The module that gives the REPL the
subscription builder is [`fava`](../../modules/fava/README.md#keep-a-subscription); the traffic
card is [`fava_relay`](../../modules/fava_relay/README.md#watch-raw-traffic).

## How it works

A subscription asks every relay it uses. Without `.close_on_eose()` each relay's request stays open
for live events until the subscription is closed. With it, `fava-subscriptions` releases a relay's
request when that relay sends `EOSE`, after the events it sent were delivered, and
`fava-relay` writes `CLOSE` only if no other subscription still holds that request. A slow relay
does not hold a fast one: each relay's request ends on its own `EOSE`. The subscription itself
stays started (and keeps what it received) until `.stop()`.

The script starts an ordinary subscription for Alice on relays A and B (the control, which also
connects both sockets), then Bob's with `.close_on_eose()` on the same relays.

## Run

The script reads two relays, `$relay` (A) and `$fallback` (B). `with-relay` starts both fixture
relays and fills in their addresses. The script puts its notes on them with `nak event`, so `nak`
must be on `PATH`, and it needs a terminal for the cards. `bazel run` starts in its runfiles
directory, so the script path is absolute; the script is the session's input (`-c` would replace
the init file instead). From the repository root:

```sh
tools/bazelw run //examples/fava-repl:with-relay -- ordinary \
  --var 'relay={relay}' --var 'fallback={fallback}' \
  "$PWD/examples/fava-repl/showcase/subscriptions-close-on-eose/subscriptions-close-on-eose.fava"
```

The statements run as if typed, the two cards open expanded, and you are left at the prompt.
`with-relay` ends the REPL and the fixture relays after five minutes (its default deadline);
Ctrl-C ends the whole run at once. Both
fixture relays answer at once, so this shows each relay closing its own request, not a slow relay
waiting on a fast one. Select a card chip with Option+Down and Left/Right. Each card names its relay
once in its header, and its rows read (ports vary; the two cards' order does not matter):

```text
Traffic log · 127.0.0.1:57757 · 7 frames · 1–7 of 7 · page 1/1
0001 → REQ fava-2 {"authors":["36b8…"],"kinds":[1]}
0002 ✓ write completed
0003 ← fava-2 EVENT kind:1 a6c88d36 "Bob on relay A"
0004 ← fava-2 EOSE
0005 → CLOSE fava-2
0006 ✓ write completed
0007 ← fava-1 EVENT kind:1 9970ad3e "Alice live on relay A"
```

`fava-2` is Bob's one-shot request: `REQ`, `EVENT`, `EOSE`, `CLOSE`. `fava-1` is Alice's ordinary
request; it is never closed, and the last row is a live note it still delivers (relay A only, so
relay B's card ends at 6 frames). `$once.requests()` is empty and `$once.event_count` is 2: the
subscription is open but holds no request. Press `/` in a card and type `close` to keep the
`CLOSE` rows. The script's wire checks also run in the test harness (`/expand` lines left out):

```sh
tools/bazelw test //examples/fava-repl:fava_scripts --test_arg=close_on_eose
```
