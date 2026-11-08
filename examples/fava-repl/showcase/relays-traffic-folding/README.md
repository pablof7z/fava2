# relays-traffic-folding

Two independent subscriptions share one pending REQ; changing a live filter adds an author
without restarting either subscription. The traffic widget shows the actual messages throughout.
The module that gives the REPL `TrafficLog` and its card, with the Rust an app writes, is
[`fava_relay`](../../modules/fava_relay/README.md#watch-raw-traffic).

## How it works

A relay waits a debounce (the script sets two seconds) before it writes REQs, so subscriptions
that start inside it share one REQ. Changing a live filter adds a new REQ for what is new (Carol),
and the shared REQ keeps serving the other subscriptions. Only when the peer is dropped and one
subscription holds the REQs does the relay consolidate: it writes one REQ for the current full
filter, waits for its EOSE, then sends `CLOSE` for the old ones. The traffic log is a collector
the connection calls with each raw message, before decoding, so it holds exactly the frames
above. The card parses each frame for display, one line per frame, such as
`0004 ← relay.primal.net fava-2 EOSE` or `0007 → relay.primal.net CLOSE fava-2`; a frame that
does not parse shows raw.

## Run

The script opens with `run!("relay")`: it reads `$relay`, an existing relay URL, and asks for it
(Damus, Primal or a URL you type) when `--var relay` is not given. Start any relay (for example
`ws://127.0.0.1:7777`) and run it at a terminal, as the init file or as the session's input. The
script stores its notes with `nak event`, so `nak` must be on `PATH`:

```sh
tools/fava-repl -c examples/fava-repl/showcase/relays-traffic-folding/relays-traffic-folding.fava --var relay=ws://127.0.0.1:7777
```

The script opens the traffic card and leaves you at the prompt. It uses a two-second REQ
debounce so Alice's and Bob's subscriptions start before anything is written. Watch one
`REQ` with both authors, two stored `EVENT`s and its `EOSE`. `$main` contains only Alice's
note; `$peer` contains only Bob's. The earlier kind:0 warm-up connects the socket before the
log starts and stays outside the captured conversation.

Add Carol while **both subscriptions remain alive**:

```text
$filter.authors([$alice, $carol])
wait!($main.event_count == 2)
```

`$filter` is the same shared `Filter` that `$main` reads. Its setter notifies the subscription;
the script makes no `Req::set_filters` call. A new REQ asks only for Carol's backfill. The
Alice/Bob REQ stays shared, so there is no union REQ yet. `$main` now contains Carol and Alice;
`$peer` still contains Bob.

Optionally release the independent Bob subscription:

```text
drop($peer)
wait!($r.subscriptions().count == 2)
```

Now `$main` is the sole holder of its two REQs. A fresh REQ asks for its current full filter,
Alice and Carol, with `limit:1`. Its `EOSE` precedes the `CLOSE`s for the old Alice/Bob and Carol
REQs. Bob is absent from the new filter. The second remaining REQ is the kind:0 warm-up.

Select the expanded traffic chip with Option+Down and Left/Right. The card is a fixed 12 frames
tall and its header shows the page. PageUp/PageDown change page; Home reaches the beginning, End
follows arrivals. `/` starts a fuzzy filter over the row text and the raw frame, live as you
type (`req fava-2` or `eose`); Enter keeps it and Esc clears it. Up from the chip selects a
frame, and Enter on it prints that frame's exact text. Esc otherwise returns to the prompt. `/collapse $traffic` collapses it to its chip, `/hide $traffic` removes it from the bar and `/expand $traffic` brings it back open. `$traffic.stop()` stops
capture and keeps the history available.
