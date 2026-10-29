# publication_progress

When Alice taps Post, her client shows the post going out: signed, then each relay's answer, a
retry for a relay that refused, and a cancel button. A publication is that record, and
`$scope.publication(id)` keeps it live. `modules/publication_progress` binds `fava_publications`
(`PublicationState`, `PublicationRecord`) and draws a live publication as a card at a terminal.

The lines are [`fava-repl`](../../README.md)'s language; what each field means is in
[`fava-publications`' README](../../../../crates/fava-publications/README.md). The script runs
against the fixture's relays: `$env.FAVA_E2E_ACCEPT_URL` accepts events,
`$env.FAVA_E2E_REFUSE_URL` refuses them, and `$env.FAVA_E2E_INDEXER_URL` holds relay lists.

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=publication-progress python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/publication_progress/scripts/progress.txt
```

## Post and watch it land

`publish` returns at once with the post still unsigned, so the client can show it as sending
straight away. Signing and delivery go on; the state is current each time it is read:

```text
use fava::Scope
use fava_signer_local::LocalSigner
use fava_event_builder::EventBuilder

$accept = $env.FAVA_E2E_ACCEPT_URL
$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
$to_accept = $fava.scoped(Scope::new().with_signer($alice_signer).with_exclusive_relays([$accept]))

$post = EventBuilder::new().kind(1).content("Sunset over the harbour tonight").finalize($alice)
$id = $to_accept.publish($post)
$sending = $to_accept.publication($id)
wait!($sending.record.is_terminal() == true)
$sending.record.answers
# {"ws://127.0.0.1:…": {"Accepted": {"message": ""}}}
```

## A relay says no

A relay that refuses says why, in its own words, and the client shows it next to that relay.
Retrying sends the same signed event again, to that relay only, as a new publication:

```text
$refuse = $env.FAVA_E2E_REFUSE_URL
$to_refuse = $fava.scoped(Scope::new().with_signer($alice_signer).with_exclusive_relays([$refuse]))
$second = EventBuilder::new().kind(1).content("Same sunset, better photo").finalize($alice)
$second_id = $to_refuse.publish($second)
$refused = $to_refuse.publication($second_id)
wait!($refused.record.is_terminal() == true)
$refused.record.answers
# {"ws://127.0.0.1:…": {"Refused": {"message": "refused by owned fixture"}}}

$only_refuse = $fava.scoped(Scope::new().with_exclusive_relays([$refuse]))
$retry = $only_refuse.publication($only_refuse.publish($refused.record.event))
assert_eq!($retry.record.event.id, $refused.record.event.id)
```

## Let the routers choose

A post with no relays named goes where the session's routers send it ([`routing`](../routing/)).
fava-router-outbox looks Alice's relay list up on the indexer, finds none, and
fava-router-fallback's two relays are the targets. The post is done once both have answered:

```text
use routing::{outbox, fallback}
fallback().add($accept)
fallback().add($refuse)
outbox().add($env.FAVA_E2E_INDEXER_URL)
$routed_scope = $fava.scoped(Scope::new().with_signer($alice_signer))
$routed_post = EventBuilder::new().kind(1).content("Heading home").finalize($alice)
$routed_id = $routed_scope.publish($routed_post)
$routed = $routed_scope.publication($routed_id)
wait!($routed.record.is_terminal() == true)
assert_eq!($routed.record.accepted_relays(), [$accept])
```

Until fava-router-outbox has an indexer, an author it knows no list for stays unresolved and the
post's routing never finishes.

## Cancel

Alice cancels a post. Delivery stops, and the record stays readable, marked stopped:

```text
$regret = EventBuilder::new().kind(1).content("Typo in the last post, ignore").finalize($alice)
$regret_id = $to_accept.publish($regret)
$fava.default().stop_publication($regret_id)
$cancelled = $to_accept.publication($regret_id)
assert_eq!($cancelled.record.stopped, true)
```

## The chip and the card

At a terminal a bound live publication is a chip on the status bar, a spinner and the relays that
answered, such as `⠹ 1/2`, and `/show $p` (or Enter on the chip) expands it to a card: a status
badge, the post, and a row per relay with its answer. Start `tools/cargow run -p fava-repl` with
no environment and post to two relays that will not answer, so it stays up:

```text
$k = LocalSigner::generate()
$s = $fava.scoped(Scope::new().with_signer($k).with_exclusive_relays(["wss://relay.example", "ws://127.0.0.1:9"]))
$p = $s.publication($s.publish(EventBuilder::new().kind(1).content("hello").finalize($k.public_key())))
```

Option+Down moves into the bar and Up from the chip selects a row of the card: `s` cancels, and `r`
on a refused relay retries it into `$p_retry`, which gets a chip of its own. When the post is over
the chip leaves a summary, such as `$p: stopped after 1 of 2 relays answered`.
[`fava-repl`'s README](../../README.md#live-widgets) shows the card; `tests/pty.rs` drives it
through a pseudo-terminal.
