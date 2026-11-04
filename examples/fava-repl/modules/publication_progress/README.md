# publication_progress

When Alice taps Post, her client shows the post going out: signed, then each relay's answer, a
retry for a relay that refused, and a cancel button. A publication is that record, and
`$scope.publication(id)` keeps it live. `modules/publication_progress` binds `fava_publications`
(`PublicationState`, `PublicationRecord`) and draws a live publication as a card at a terminal.

The lines are [`fava-repl`](../../README.md)'s language; what each field means is in
[`fava-publications`' README](../../../../crates/fava-publications/README.md). The script runs
against the fixture's relays, which the launcher gives it: `$accept` accepts events, `$refuse`
refuses them, and `$indexer` holds relay lists. The script's opening statements build `$fava`
and install the outbox and fallback routers with no relay (`OutboxRouter::new($fava)`,
`FallbackRouter::new()`, `$fava.routing().install(..)`).

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile publication-progress --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- -c /dev/null --var accept={accept} --var refuse={refuse} --var indexer={indexer} \
  < examples/fava-repl/showcase/publication-progress/publication-progress.fava
```

## Post and watch it land

`publish` returns at once with the post still unsigned, so the client can show it as sending
straight away. Signing and delivery go on; the state is current each time it is read:

```text
$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$fava.log_in($alice_signer)

$post = EventBuilder::new().kind(1).set_content("Sunset over the harbour tonight").finalize($alice)
$id = $fava.publish($post).only_on_relays([$accept]).start()
$sending = $fava.publication($id)
wait!($sending.record.is_terminal() == true)
$sending.record.answers
# {"ws://127.0.0.1:…": {"Accepted": {"message": ""}}}
```

## A relay says no

A relay that refuses says why, in its own words, and the client shows it next to that relay.
Retrying sends the same signed event again, to that relay only, as a new publication:

```text
$second = EventBuilder::new().kind(1).set_content("Same sunset, better photo").finalize($alice)
$second_id = $fava.publish($second).only_on_relays([$refuse]).start()
$refused = $fava.publication($second_id)
wait!($refused.record.is_terminal() == true)
$refused.record.answers
# {"ws://127.0.0.1:…": {"Refused": {"message": "refused by owned fixture"}}}

$retry = $fava.publication($fava.publish($refused.record.event).only_on_relays([$refuse]).start())
assert_eq!($retry.record.event.id, $refused.record.event.id)
```

## Let the routers choose

A post with no relays named goes where the session's routers send it ([`routing`](../routing/)).
fava-router-outbox looks Alice's relay list up on the indexer, finds none, and
fava-router-fallback's two relays are the targets. The post is done once both have answered:

```text
$fallback_router.add($accept)
$fallback_router.add($refuse)
$outbox_router.add($indexer)
$routed_post = EventBuilder::new().kind(1).set_content("Heading home").finalize($alice)
$routed_id = $fava.publish($routed_post).start()
$routed = $fava.publication($routed_id)
wait!($routed.record.is_terminal() == true)
assert_eq!($routed.record.accepted_relays(), [$accept])
```

Until fava-router-outbox has an indexer, an author it knows no list for stays unresolved and the
post's routing never finishes.

## Cancel

Alice cancels a post. Delivery stops, and the record stays readable, marked stopped:

```text
$regret = EventBuilder::new().kind(1).set_content("Typo in the last post, ignore").finalize($alice)
$regret_id = $fava.publish($regret).only_on_relays([$accept]).start()
$fava.stop_publication($regret_id)
$cancelled = $fava.publication($regret_id)
assert_eq!($cancelled.record.stopped, true)
```

## The chip and the card

At a terminal a bound live publication is a chip on the status bar, a spinner and the relays that
answered, such as `⠹ 1/2`, and `/show $p` (or Enter on the chip) expands it to a card: a status
badge, the post, and a row per relay with its answer. Start `tools/cargow run -p fava-repl` with
no environment and post to two relays that will not answer, so it stays up:

```text
$k = LocalSigner::generate()
$p = $fava.publication($fava.publish(EventBuilder::new().kind(1).set_content("hello").finalize($k.public_key())).with_session($k).only_on_relays(["wss://relay.example", "ws://127.0.0.1:9"]).start())
```

Option+Down moves into the bar and Up from the chip selects a row of the card: `s` cancels, and `r`
on a refused relay retries it into `$p_retry`, which gets a chip of its own. When the post is over
the chip leaves a summary, such as `$p: stopped after 1 of 2 relays answered`.
[`fava-repl`'s README](../../README.md#live-widgets) shows the card; `tests/pty.rs` drives it
through a pseudo-terminal.
