# relays-traffic-folding

Two independent subscriptions share one pending REQ; changing a live filter adds an author
without restarting either subscription. The traffic widget shows the actual messages throughout.
The module that gives the REPL the traffic collector and cards, with the Rust an app writes, is
[`fava_relay`](../../modules/fava_relay/README.md#watch-raw-traffic).

## How it works

A relay waits a debounce (the script sets two seconds) before it writes REQs, so subscriptions
that start inside it share one REQ. Changing a live filter adds a new REQ for what is new (Carol),
and the shared REQ keeps serving the other subscriptions. Only when the peer is dropped and one
subscription holds the REQs does the relay consolidate: it writes one REQ for the current full
filter, waits for its EOSE, then sends `CLOSE` for the old ones. The traffic card is a collector
the connection calls with each raw message, before decoding, so it shows exactly the frames above.

## Run

The script reads `$relay`, an existing relay URL. Start any relay (for example
`ws://127.0.0.1:7777`) and run it at a terminal, as the init file or as the session's input. The
script stores its notes with `nak event`, so `nak` must be on `PATH`:

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c "$PWD/examples/fava-repl/showcase/relays-traffic-folding/relays-traffic-folding.fava" --var relay=ws://127.0.0.1:7777
```

The script opens the traffic card and leaves you at the prompt. It uses a two-second REQ
debounce so Alice's and Bob's subscriptions start before anything is written. Watch one
`REQ` with both authors, two stored `EVENT`s and its `EOSE`. `$main` contains only Alice's
note; `$peer` contains only Bob's. The earlier kind:0 warm-up connects the socket before the
monitor attaches and stays outside the captured conversation.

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

Select the expanded traffic chip with Option+Down and Left/Right. PageUp/PageDown browse the
complete wrapped history; Home reaches the beginning, End follows arrivals, and Esc returns to
the prompt. `/hide $traffic` collapses it; `/show $traffic` opens it again. `$traffic.stop()` stops
capture and keeps the history available.

The terminal test drives it against the ordinary fixture's relay:

```sh
tools/bazelw test //examples/fava-repl:fava_relay_terminal --test_arg=traffic_is_a_live_widget_with_complete_navigable_history
```
