# publication-progress

What happened to a publication, driven from a REPL. You publish an event to named
relays or let a router choose them, then read what each relay answered, whether the
publication has ended, and which relays the route picked. A relay that never answers
leaves its destination unanswered and the publication open: only a relay's own answer
settles a destination. The commands are the shared ones of
[`e2e-repl`](../../crates/e2e-repl/README.md) plus `/publication`, `/route`, `/relay`
and `/silence`.

```sh
examples/e2e/publication-progress/run.sh                                  # a person types
examples/e2e/publication-progress/run.sh < examples/e2e/publication-progress/scripts/progress.txt
```

`run.sh` starts the fixture relays and gives their addresses to the REPL:
`$env.FAVA_E2E_ACCEPT_URL` (answers OK true), `_REFUSE_URL` (OK false, "refused by owned
fixture"), `_SILENCE_URL` (reads the EVENT, never answers), `_FAILURE_URL` (ends the
connection after the EVENT), `_INDEXER_URL` (holds control events) and `_LATER_URL` (a relay
a control event names).

## A session

```text
> $me = /key generate
> /account add-signer $me.secret_key
> /account select $me.public_key
> $sent = /publication publish "hello" --kind 1 --fixed --relay $env.FAVA_E2E_ACCEPT_URL --relay $env.FAVA_E2E_REFUSE_URL
{"publication":1,"event_id":"…","routed":false}
> /publication wait $sent.publication --terminal
{"publication":1,…,"terminal":true,"published":false,"destination_count":2,…}
> /publication show $sent.publication --relay $env.FAVA_E2E_REFUSE_URL
{…,"answer":"Refused","message":"refused by owned fixture"}
```

A fixed publication ends once every named relay answered; one refusal keeps it from being
published. Without `--fixed` the app's router chooses the relays, and the publication stays
open while the router is still looking:

```text
> $routed = /publication publish "hello" --kind 1
> $first = /route $routed.publication --destination $env.FAVA_E2E_ACCEPT_URL --destination $env.FAVA_E2E_REFUSE_URL
> /publication publish $env.FAVA_E2E_LATER_URL --kind 30078 --fixed --relay $env.FAVA_E2E_INDEXER_URL
> /route $routed.publication --after $first.revision --destination … --destination $env.FAVA_E2E_LATER_URL
> /publication wait $routed.publication --accepted $env.FAVA_E2E_LATER_URL --terminal
```

## The Rust behind it

Publishing is one call on a scope; the state is a snapshot with one answer per relay:

```rust
let scope = Scope {
    sources: Sources { exclusive_relays: Update::set(Some(relays)), ..Sources::default() },
    ..Scope::default()
};
let publication = fava.scoped(scope).publish(EventBuilder::new(Kind::TextNote, "hello"))?;
let state = publication.current().expect("retained");
state.answer(&relay);       // None (unanswered), Some(Sent::Accepted { .. }) or Some(Sent::Refused { .. })
state.is_terminal();        // every destination answered and no router is still looking
state.published();          // the done-when rule holds
```

A routed publication (`fava.publish(event)`, no relays) keeps its route, which is a live
value:

```rust
let route: Route = publication.route().expect("routed while routers look");
let mut live = route.live();
e2e_repl::wait_until(&mut live, |state| Ok(state.destinations().len() == 3)).await?;
```

The router is the app's own. It follows one subscription whose relays are only the indexer,
turns the control events it finds into a live set of relay URLs, and adds that set to the two
fixed relays every time the engine asks. A change to the set wakes the engine, so the route
expands without the app doing anything:

```rust
let named = fava
    .scoped(Scope { sources: Sources { exclusive_relays: Update::set(Some(indexer_only)), ..Sources::default() }, ..Scope::default() })
    .subscribe(Request::new([control_events]))?
    .flat_map(|control| control.event().content.parse::<RelayUrl>().ok());

impl Router for ExpandingRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> { /* initial + named */ }
}
```

`Commands::configure` installs it while the REPL builds its `Fava`: `fava.routers(|_| Routers::new().with(router))`.

## Commands

```text
/publication publish <content> --kind <n> [--as <key>] [--fixed [--relay <url>...]]
/publication wait <n> [--signed] [--terminal] [--published] [--destination|--accepted|--refused <url>]...
/publication show <n> [--relay <url>]
/publication idle <n> --ms <ms>
/publication count
/route <n> [--destination <url>]... [--after <revision>]
/relay drops <url> --count <n> --within-ms <ms>
/silence witness <event>
```

Plus `/key` and `/account` from `e2e-repl`. A publication is asked for with `--kind`; there is
no default kind.

## Automated run

`scripts/progress.txt` runs, in order: a fixed publication to an accepting and a refusing relay
(exact answers, the refusal's message, ended and not published); a relay that ends the
connection after the EVENT (two connections ended within 1.5 s show the event was written
again, and the destination is still unanswered and the publication open); a relay that reads
the EVENT and says nothing (the fixture reports the EVENT it read, then the publication stays
unchanged for 750 ms, a deadline of the observer and not of the publication); a fixed
publication with no relay (refused before admission, the retained publications unchanged); and
a routed publication (the same exact answers, still open, then a control event on the indexer
names a relay, the same route expands, the original event is delivered there, and the
publication ends published and releases its route).

Cargo: `cargo test -p fava2-publication-progress --test e2e`. Bazel:
`//examples/e2e/publication-progress:e2e`. Both pipe `scripts/progress.txt` to the binary under
`run-supervised.py` with the `publication-progress` profile, so a person runs what the suite
checks. Cargo and `run.sh` require `FAVA_E2E_ORDINARY_RELAY_BIN` from their caller. Fixture
contracts are in [`e2e-support/live`](../../crates/e2e-support/live/README.md); the silent
relay's receipt is the Unix socket `FAVA_E2E_SILENCE_RECEIPT_SOCKET`, a fixture observation and
never a relay answer.
