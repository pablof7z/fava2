# fava-publications

`fava-publications` owns durable local publication intent. A publication starts
as an application-supplied builder or signed event, progresses through signing
and Events acceptance, and retains the destinations and delivery outcomes that
belong to that one intention.

## Responsibilities and owned state

The owner retains stable `PublicationId` values, the exact input event,
selected author, the signed event once it exists, an error if signing or the
event failed, pending local projection, acquired destination URLs, relay
answers with their exact messages, and a revisioned complete level. `PublicationStore`
backends persist that level atomically. Explicit destinations are closed;
routed destinations come from the shared `fava_routing::Routing` engine. Router
identity and policy reasons are not publication state.

## Publish a signed event to an explicit relay

```rust,ignore
use std::collections::BTreeSet;
use fava_accounts::Accounts;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{MemoryPublicationStore, Publications, PublishOptions};
use fava_relay::Relay;
use fava_relay_pools::RelayPool;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};

let store: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
let events = Events::new(store);
let publications =
    Publications::new(MemoryPublicationStore::new(), Accounts::new(), events.clone())?;
let relays = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
publications.install_relays(relays);
let relay = RelayUrl::parse("wss://relay.example")?;
let event = EventBuilder::new(Kind::TextNote, "durable intent")
    .finalize(&Keys::generate())?;

let publication = publications
    .publish(event, PublishOptions {
        on_relays: BTreeSet::from([relay]),
        routing: false,
        ..PublishOptions::default()
    })
    .expect("a signed publication is durably accepted");
publications.advance_event_acceptance();

let state = publication.current().unwrap();
assert!(state.event().is_some() && state.error().is_none());
// A destination has no answer until the relay returns
// Accepted { message } or Refused { message } with its exact message.
```

The event input carries no relay selection; `PublishOptions` contains the
resolved relay work and account. For an `EventBuilder`, attach and select an
Accounts signer. Publications retains `Accounts::wait_and_sign` and progresses
as the signer becomes available. An unsigned input for
an account with no attached signer returns `PublishError::NoSigner` before any
durable publication is admitted. An attached signer that is temporarily
unavailable is instead admitted and remains waiting.

A publish needs relay work and either an explicit relay or routing. Otherwise
it returns `PublishError::NoDeliveryPath` before admission. A routed publication
may start with no destination and wait for router-selected relays.

## Build a reply from an accepted Events record

```rust,ignore
use fava_publications::{reply, AcceptedEventReference};

let target = AcceptedEventReference::from_record(&accepted_record);
let mut builder = reply(&target).expect("the target has a valid reply form");
builder.content = "I agree".into();

// `builder` is an ordinary EventBuilder: pass it to Publications to sign and publish.
```

The constructor carries the target's NIP-10 thread facts; it does not choose a
relay or publish by itself.

## Boundary

Publications does not own signer keys, accepted event truth, route policy, or
connection state. For each destination absent from the answer map it holds one
`relay.send` future, which keeps that relay connected; it records the first
answer with its message and then drops the future, releasing the relay.
