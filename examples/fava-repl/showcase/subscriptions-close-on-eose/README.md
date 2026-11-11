# subscriptions-close-on-eose

`.close_on_eose()` ends each relay's request at that relay's `EOSE`, and the live traffic cards
show it: `REQ`, `EVENT`, `EOSE`, then `CLOSE`, on each relay separately, while an ordinary
subscription's `REQ` on the same relays stays open. The module that gives the REPL the
subscription builder is [`fava`](../../modules/fava/README.md#keep-a-subscription); the traffic
card is [`fava_relay`](../../modules/fava_relay/README.md#watch-raw-traffic).
The [presentation module](../../modules/presentation/README.md) supplies the styled guide.

## How it works

A subscription asks every relay it uses. Without `.close_on_eose()` each relay's request stays open
for live events until the subscription is closed. With it, `fava-subscriptions` releases a relay's
request when that relay sends `EOSE`, after the events it sent were delivered, and
`fava-relay` writes `CLOSE` only if no other subscription still holds that request. A slow relay
does not hold a fast one: each relay's request ends on its own `EOSE`. The subscription itself
stays started (and keeps what it received) until `.stop()`.

`$keeper` is Alice's ordinary subscription on relays A and B: it keeps both requests open for
live notes. `$once` is Bob's subscription with `.close_on_eose()` on those relays: each relay's
request closes at its own EOSE while the subscription retains its two notes.

## Run

The script starts its two disposable relays with `run!("relays/ordinary")`. Each command returns
`{address, pid}` after the relay binds and registers its owner's cleanup for session exit. The
script puts its notes on them with `nak event`, so `nak` must be on `PATH`, and it needs a terminal
for the cards. From the repository root:

```sh
tools/fava-repl examples/fava-repl/showcase/subscriptions-close-on-eose/subscriptions-close-on-eose.fava
```

The introduction is one inline `PresentationWidget` snapshot in the transcript. The script then
creates one retained guide: `ref!` parts follow its phase, detail and step bindings, and Alice's
native live event count. It stays expanded while steps change; it is never rebuilt or re-expanded.
Alice is cyan and Bob yellow. Five observation points open one traffic card at a time; each prompt
repeats what to look for, so the card and cue fit in an ordinary terminal and the cue
stays visible in a short terminal. At each `Press enter to continue` prompt, press Enter to advance:

1. Before setup: read what the comparison will demonstrate; the relay lifetimes have not started.
2. With relay A's card empty: Alice's requests already exist; Bob's are about to start.
3. After Bob's backfill: inspect `REQ`, `EVENT`, `EOSE`, `CLOSE` on relay A. Bob holds no
   requests; Alice still holds one per relay.
4. The script switches to relay B's card for the same four frames on that relay.
5. After Alice's live note: relay A's card returns with a `fava-1 EVENT` after Bob's `CLOSE`; relay B stays at
   six rows. Closing Bob's requests did not close Alice's.

The guide and active traffic card fit at 80×24. The source keeps its statement-local display
comments: selected cards/narration render, while setup and assertions execute quietly. The final
Enter leaves you at the prompt.
Ctrl-D ends the session and cleans up both relay owners, their children and temporary databases.
Each relay also expires after 180 seconds, including while the REPL is active; set `$relay_ttl`
before running the command to change that absolute lifetime. Pauses wait for your answer and count
toward that relay lifetime; they do not consume the command's execution deadline. Both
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
`CLOSE` rows. The script's wire checks and selected inline text also run headlessly in the test harness,
with the card instructions and interactive pauses omitted. That regression checks the protocol;
the Enter pauses require a real terminal run:

```sh
tools/bazelw test //examples/fava-repl:fava_scripts --test_arg=close_on_eose
```
