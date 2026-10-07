# fava-publications

`fava-publications` owns durable local publication intent. Admission fixes one
complete Event. Builders and all-zero input Events wait for signing with an
all-zero placeholder signature; signing may replace only that signature.
Publication progress never removes the retained Event.

## Responsibilities and owned state

The owner retains stable `PublicationId` values, one Event, an
error if signing or the event failed, whether the publication was stopped,
acquired destination URLs, relay
answers with their exact messages, and a revisioned complete level. `PublicationStore`
receives the changed `PublicationRecord`, including terminal transitions. The configured
adapter owns its encoding, storage and retention. `fava-publications-store-json` stores one file
per publication in the app's directory and deletes terminal records. Final results stay readable
in memory. Explicit destinations are closed;
routed destinations come from the shared `fava_routing::Routing` engine. Router
identity and policy reasons are not publication state. The routed request carries
the retained Event as a fixed snapshot when the route opens, including before signing.
Signing does not update that snapshot. The publication's author comes from `event.pubkey`.

## Publish a signed event to an explicit relay

```rust
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let dir = std::env::temp_dir().join(format!("fava-publications-readme-{}", std::process::id()));
# std::fs::create_dir_all(&dir)?;
# std::env::set_current_dir(&dir)?;
# let (transport, _control) = fava_relay::channel_transport::ChannelTransport::new();
use std::collections::BTreeSet;
use fava_accounts::Accounts;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{
    Publications, default_done_when,
};
use fava_publications_store_json::JsonPublicationStore;
use fava_relay::Relay;
use fava_relay_pools::RelayPool;
use fava_routing::Routing;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};

let store: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
let events = Events::new(store);
let relays = RelayPool::new({
    let events = events.clone();
    move |url| Relay::new(url, transport.clone(), events.clone())
});
let publications = Publications::new(
    JsonPublicationStore::new(dir.join("publications")),
    Accounts::new(),
    events,
    relays,
    Routing::new(),
    default_done_when,
)?;
let relay = RelayUrl::parse("wss://relay.example")?;
let event = EventBuilder::new(Kind::TextNote, "durable intent")
    .finalize(&Keys::generate())?;

let publication = publications
    .publish(event, ResolvedScope::from(Scope {
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
            ..Default::default()
        },
        ..Default::default()
    }))
    .expect("a signed publication is durably accepted");
publications.advance_event_acceptance();

let state = publication.current().unwrap();
assert!(state.event().verify_signature() && state.error().is_none());
// A destination has no answer until the relay returns
// Accepted { message } or Refused { message } with its exact message.
# std::fs::remove_dir_all(&dir)?;
# Ok(())
# }
```

The event input carries no relay selection; the owner receives the fixed
`ResolvedScope` directly. Its explicit destinations come from Scope: exclusive
relays when supplied, otherwise `on_relays` plus incremental router destinations.
For an `EventBuilder`, attach and select an
Accounts signer. Publications retains `Accounts::wait_and_sign` and progresses
as the signer becomes available. A builder or all-zero Event for
an account with no attached signer returns `PublishError::NoSigner` before any
durable publication is admitted. An attached signer that is temporarily
unavailable is instead admitted and remains waiting.

A publish needs relay work and either an explicit relay or routing. Otherwise
it returns `PublishError::NoDeliveryPath` before admission. A routed publication
may start with no destination and wait for router-selected relays. A store
that fails the admission write returns `PublishError::Store` and retains
nothing; a store failure after admission loses that write on restart and
nothing else.

## Stop and observe one publication

`Publication::stop()` first commits the publication's stopped fact, then ends
its signing, route, and unanswered relay-send work. It is idempotent. Stopping
does not remove or hide the retained event, destination URLs, or relay answers,
and it never invents an answer for a silent relay. The stopped fact closes a
routed destination set, so a stopped publication is terminal even when some
destinations have no answer.

`PublicationState::published()` is the app's "done": the `done_when` given to
`Publications::new` (`FavaBuilder::done_when` on `Fava`), evaluated at every
committed state and again for every state read back at startup. `default_done_when`
is "accepted by 2 relays, or by every relay when fewer were provided, and at
least one", and only once the routers have finished. To ask whether every
relay accepted, read `answers()`.

A routed publication's destination set closes when its route reports
`finished()`. Until then `routing()` is true and ordinary completion is not
terminal. Stop or failure is terminal immediately and releases Publications' owned
signing, route and send handles.

`Publication::changed()` is the publication-local wait. Each cloned handle
reports retained revisions independently, changes to sibling publications do
not wake it, and it returns `false` after the owner shuts down once
the handle has reported any final revision. Callers reread
`current()` after every `true`; no raw change channel is exposed by a
publication handle.

## Build a reply from an event record

```rust
# use std::sync::Arc;
# use fava_event_model::{EventRecord, Source};
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};
# let note = EventBuilder::new(Kind::TextNote, "gm").finalize(&Keys::generate())?;
# let event_record = EventRecord::new(Arc::new(note), [Source::Local]);
use fava_publications::{reply, EventTarget};

let target = EventTarget::from_record(&event_record);
let mut builder = reply(&target).expect("the target has a valid reply form");
builder.content = "I agree".into();

// `builder` is an ordinary EventBuilder: pass it to Publications to sign and publish.
# Ok::<(), Box<dyn std::error::Error>>(())
```

The constructor carries the target's NIP-10 thread facts; it does not choose a
relay or publish by itself.

A repost embeds its target's complete Event in content, so construct a
`RepostTarget` with `RepostTarget::try_from(target)` first. That conversion
rejects a target with the all-zero placeholder signature of an unsigned local
publication; it does not verify the signature again (events are verified once, at
ingest). Ordinary replies and tags continue to accept `EventTarget`.

## Boundary

Publications does not own signer keys, accepted event truth, route policy, or
connection state. It first hands the retained Event to Events, whose acceptance
verifies its id and signature and stores it; only after that acceptance succeeds
may Publications start relay sends. An all-zero or otherwise invalid Event is
never sent. For each destination absent from the answer map it holds one
`relay.send` future, which keeps that relay connected; it records the first
answer with its message and then drops the future, releasing the relay. Stopping
releases that work without turning absence into a delivery state.
