# fava_publications

REPL binding of [`fava-publications`](../../../../crates/fava-publications/README.md):
`PublicationState` and `PublicationRecord`, what `$fava.publication(id)` keeps live. A terminal draws
a live `PublicationState` as a chip and a card ([`publication_card.rs`](publication_card.rs)). Script
that uses it: [`publication-progress`](../../showcase/publication-progress/).

When a user taps Post, the app shows the post going out: signed, then each relay's answer, a retry
for a relay that refused, and a cancel button. `publish(..).start()` returns a `PublicationId` at
once, with the post still unsigned, so the app can show it as sending right away. Signing and
delivery go on, and the state is current each time it is read.

## Post and watch it land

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

```rust,ignore
let id = fava.publish(draft).only_on_relays([relay]).start()?;
let mut progress = fava.publication(id).expect("admitted publication");
loop {
    let state = progress.snapshot();
    println!("answers: {:?}", state.record.answers);
    if let Some(error) = &state.signing_error {
        eprintln!("signing failed: {error}");
        break;
    }
    if state.record.is_terminal() {
        break;
    }
    progress.changed().await?;
}
```

## A relay says no

A refusing relay says why, in its own words, and the app shows it next to that relay. Retrying
publishes the same signed event again, to that relay only, as a new publication.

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

```rust,ignore
let retry = fava.publish(refused.record.event.clone()).only_on_relays([relay]).start()?;
```

## Let the routers choose

A post with no relays named goes where the session's routers send it
([`fava_router_outbox`](../fava_router_outbox/README.md)). The outbox router looks Alice's relay list
up on the indexer, finds none, and the fallback router's relays are the targets. The post is done
once every target has answered; `record.targets` grows as routing proceeds and
`record.accepted_relays()` is who took it.

```text
$routed_id = $fava.publish($routed_post).start()
$routed = $fava.publication($routed_id)
wait!($routed.record.is_terminal() == true)
assert_eq!($routed.record.accepted_relays(), [$accept])
```

An outbox router with no indexer leaves an author it knows no list for unresolved, so the post's
routing never finishes.

## Cancel

Cancelling stops delivery; the record stays readable, marked stopped.

```text
$fava.stop_publication($regret_id)
$cancelled = $fava.publication($regret_id)
assert_eq!($cancelled.record.stopped, true)
```

```rust,ignore
fava.stop_publication(id)?;
assert!(fava.publication(id).unwrap().snapshot().record.stopped);
```

## The chip and the card

A bound live publication is a chip on the status bar, a spinner and the relays that answered, such
as `⠹ 1/2`. `/show $p` (or Enter on the chip) expands it to a card: a status badge, the post, and a
row per relay with its answer. Option+Down moves into the bar and Up from the chip selects a row:
`s` cancels, and `r` on a refused relay retries it into `$p_retry`, which gets a chip of its own.
When the post is over the chip leaves a summary, such as `$p: stopped after 1 of 2 relays answered`.

```text
$k = LocalSigner::generate()
$p = $fava.publication($fava.publish(EventBuilder::new().kind(1).set_content("hello")).with_session($k).only_on_relays(["wss://relay.example", "ws://127.0.0.1:9"]).start())
```

[`tests/pty.rs`](tests/pty.rs) drives the card through a pseudo-terminal;
[`fava-repl`'s README](../../README.md#live-widgets) shows it.
