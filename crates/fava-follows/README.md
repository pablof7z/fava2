# fava-follows

Interprets NIP-02 contact-list events as a live set of followed public keys, and builds the
`EventBuilder`s to add or remove keys from one. `follows` retains each selected event's followed
keys and derives their union as a live set. `followed_keys`, `follow` and `unfollow` are pure
functions over `fava-event-model::Event`.

## `follows`: a live set of followed keys

```text
pub fn follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) -> Live<BTreeSet<PublicKey>>
```

`follows` opens one live subscription for kind-3 events authored by the current `authors` set,
through the given `Scoped`. Its callback adds keys for newly selected event IDs and removes them
when those IDs leave the observation. Reading the returned `Live` derives the union.

`follows` uses live filters and requires an active Tokio runtime.

An empty `authors` set requests zero filters rather than one that matches nothing.

**Lifetime:** `follows` never returns a handle to the `Subscription` it opens; the returned `Live`
alone keeps that subscription and its relay demand alive.

```rust
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Scope, Sources, Update};
use fava_follows::follows;
use fava_live::Value;
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_primitives::EventBuilder;
use fava_test_support::TestAccount;
use fava_primitives::{Kind, RelayUrl, Tag, Timestamp};
use tokio::sync::{mpsc, oneshot};

# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# #[derive(Clone)]
# struct TestTransport {
#     connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
# }
# impl Transport for TestTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("stopped"))?;
#             opened.await.map_err(|_| TransportError::new("refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }
# struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for TestWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("closed")) })
#     }
# }

# #[tokio::main]
# async fn main() {
let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
let fava = Fava::new(
    MemoryStore::default(),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    Arc::new(TestTransport { connects }),
)
.unwrap();
let relay = RelayUrl::parse("wss://relay.example").unwrap();
let scope = fava.scoped(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
        ..Default::default()
    },
    ..Default::default()
});

let viewer = TestAccount::new("viewer");
let followed = TestAccount::new("followed").public_key();
let viewers = Value::new(BTreeSet::from([viewer.public_key()]));

// `scope` and the `Subscription` `follows` opens internally both go out of
// reach after this call; only `following` is kept.
let following = follows(&scope, viewers.live());
let mut changed = following.changes();
drop(scope); // `Scoped` is just a cheap handle; dropping it stops nothing

let connection = awaiting_connection.recv().await.unwrap();
let (writes, mut outbound) = mpsc::unbounded_channel();
let (incoming, received) = mpsc::channel(1);
assert!(
    connection
        .send(TransportSession { writer: Arc::new(TestWriter(writes)), incoming: received })
        .is_ok()
);
let subscription_id = match outbound.recv().await.unwrap() {
    OutboundFrame::Req { subscription_id, .. } => subscription_id,
    frame => panic!("expected a contact-list REQ, got {frame:?}"),
};

// Still alive with no handle but `following` itself: the event below reaches it.
let list = EventBuilder::new(Kind::CONTACT_LIST, "")
    .tag(Tag::parse(["p".to_owned(), followed.to_hex()]).unwrap())
    .created_at(Timestamp::from_secs(1))
    .finalize(viewer.public_key());
let list = viewer.sign(list).await;
incoming
    .send(Ok(InboundFrame::Event { subscription_id, event: list }))
    .await
    .unwrap();
changed.changed().await.unwrap();
assert_eq!(*following.snapshot(), BTreeSet::from([followed]));
# }
```

A realistic consumer wires `follows` into another live subscription, so that the notes feed itself
refilters whenever the followed set changes:

```rust
# use std::collections::BTreeSet;
# use std::sync::{Arc, Mutex};
# use fava::{Fava, Scope, Sources, Update};
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{
#     BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
#     TransportWriter,
# };
# use fava_primitives::EventBuilder;
# use fava_test_support::TestAccount;
# use fava_primitives::{RelayUrl, Tag, Timestamp};
# use tokio::sync::{mpsc, oneshot};
# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# impl Transport for TestTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("stopped"))?;
#             opened.await.map_err(|_| TransportError::new("refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }
# struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for TestWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("closed")) })
#     }
# }
use fava::{FilterInput, Scoped, Subscription};
use fava_follows::follows;
use fava_live::Live;
use fava_primitives::{Filter, Kind, PublicKey};

fn notes_from_followed(scope: &Scoped, viewer: PublicKey) -> Subscription {
    let following = follows(scope, Live::fixed(BTreeSet::from([viewer])));
    // Zero filters when nothing is followed yet — the same idiom `follows`
    // itself uses — not `authors([])`, which would be an unrestricted "any
    // author" request rather than "no author matches".
    let filters = following.map(|authors| {
        (!authors.is_empty())
            .then(|| {
                vec![Filter::new()
                    .kind(Kind::TEXT_NOTE)
                    .authors(authors.iter().copied())]
            })
            .unwrap_or_default()
    });
    scope.subscribe(FilterInput::live(filters), Arc::new(|_| {}))
}

# #[tokio::main]
# async fn main() {
let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
let fava = Fava::new(
    MemoryStore::default(),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    Arc::new(TestTransport { connects }),
)
.unwrap();
let relay = RelayUrl::parse("wss://relay.example").unwrap();
let scope = fava.scoped(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
        ..Default::default()
    },
    ..Default::default()
});

let viewer = TestAccount::new("viewer");
let notes = notes_from_followed(&scope, viewer.public_key());

let connection = awaiting_connection.recv().await.unwrap();
let (writes, mut outbound) = mpsc::unbounded_channel();
let (incoming, received) = mpsc::channel(2);
assert!(
    connection
        .send(TransportSession { writer: Arc::new(TestWriter(writes)), incoming: received })
        .is_ok()
);

// Only the contact-list REQ goes out: with no followed keys yet, the notes
// subscription's filters are empty, so it holds zero relay demand.
let contact_list_subscription_id = match outbound.recv().await.unwrap() {
    OutboundFrame::Req { subscription_id, filters } => {
        assert_eq!(
            filters,
            vec![Filter::new().kind(Kind::CONTACT_LIST).author(viewer.public_key())]
        );
        subscription_id
    }
    frame => panic!("expected the contact-list REQ, got {frame:?}"),
};
assert!(notes.requests().snapshot().is_empty());

// Deliver a real contact list naming one followed key.
let followed = TestAccount::new("followed").public_key();
let mut notes_demand_changes = notes.requests().changes();
let list = EventBuilder::new(Kind::CONTACT_LIST, "")
    .tag(Tag::parse(["p".to_owned(), followed.to_hex()]).unwrap())
    .created_at(Timestamp::from_secs(1))
    .finalize(viewer.public_key());
let list = viewer.sign(list).await;
incoming
    .send(Ok(InboundFrame::Event {
        subscription_id: contact_list_subscription_id,
        event: list,
    }))
    .await
    .unwrap();
notes_demand_changes.changed().await.unwrap();

// The two-layer refilter reached the notes subscription: a REQ for TextNote
// by the followed key (never the viewer) now goes out.
match outbound.recv().await.unwrap() {
    OutboundFrame::Req { filters, .. } => {
        assert_eq!(filters, vec![Filter::new().kind(Kind::TEXT_NOTE).author(followed)]);
    }
    frame => panic!("expected the notes REQ for the followed author, got {frame:?}"),
}
let notes_demands = notes.requests().snapshot();
assert_eq!(notes_demands.len(), 1);
assert_eq!(notes_demands[0].relay, relay);
# }
```

## `followed_keys`: reading one event's followed keys

```text
pub fn followed_keys(event: &Event) -> Vec<PublicKey>
```

A pure decode: every readable kind-3 `p` row's key, in the rows' order, keeping duplicates if the
event has any; any other kind yields an empty vec, since it names no contact-list rows at all. This
is what `follows` itself calls internally to turn one selected event into keys before folding them
into the union.

```rust
use fava_primitives::Event;
use fava_follows::followed_keys;
use fava_primitives::EventBuilder;
use fava_test_support::TestAccount;
use fava_primitives::{Kind, Tag};

let alice = TestAccount::new("alice").public_key();
let bob = TestAccount::new("bob").public_key();
let author = TestAccount::new("author").public_key();
let list: Event = EventBuilder::new(Kind::CONTACT_LIST, "")
    .tag(Tag::public_key(alice))
    .tag(Tag::public_key(bob))
    .tag(Tag::public_key(alice)) // duplicates are kept, not deduplicated here
    .finalize(author);
assert_eq!(followed_keys(&list), vec![alice, bob, alice]);

let note: Event = EventBuilder::new(Kind::TEXT_NOTE, "hello")
    .tag(Tag::public_key(alice))
    .finalize(author);
assert!(followed_keys(&note).is_empty()); // wrong kind: no contact-list rows to read
```

## `follow` and `unfollow`: building the next contact list

```text
pub fn follow(base: Option<&Event>, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder
pub fn unfollow(base: &Event, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder
```

`follow` with `base: None` starts a fresh, empty kind-3 list; with a `base`, it
preserves that event's content and every one of its tags, *in order*, including rows this crate
can't itself read (malformed `p` rows, hinted ones, unrelated tag kinds), and appends each of `keys`
that isn't already in the base's *readable* set, once each, at the end. `unfollow` removes
only the readable `p` rows matching `keys`, preserving every other row (malformed, hinted, unrelated)
and the original order.

```rust
use fava_primitives::Event;
use fava_follows::{follow, followed_keys, unfollow};
use fava_test_support::TestAccount;
use fava_primitives::PublicKey;

fn toggle_follow(base: Option<&Event>, target: PublicKey, author: PublicKey, now_following: bool) -> Event {
    let builder = if now_following {
        follow(base, [target])
    } else {
        unfollow(base.expect("unfollowing requires an existing list"), [target])
    };
    builder.finalize(author)
}

let author = TestAccount::new("author").public_key();
let alice = TestAccount::new("alice").public_key();

let followed = toggle_follow(None, alice, author, true);
assert_eq!(followed_keys(&followed), vec![alice]);

let unfollowed = toggle_follow(Some(&followed), alice, author, false);
assert!(followed_keys(&unfollowed).is_empty());
```
