# fava-follows

Interprets NIP-02 contact-list events as a live set of followed public keys, and edits one with
`FollowList`. `follows` retains each selected event's followed keys and derives their union as a
live set. `followed_keys` is a pure function over `fava_primitives::Event`. `FollowList` is the
kind-3 list of [`fava-nip51`](../fava-nip51/README.md) with `follow` and `unfollow`.

## `follows`: a live set of followed keys

```text
pub fn follows(fava: &Fava, authors: impl Values<PublicKey>) -> Live<BTreeSet<PublicKey>>
```

`authors` is anything `Filter::authors` takes: a key, an array, a `Vec` or a set of keys, or a
`Live` of keys (a `Live<Option<PublicKey>>`, a `Live<BTreeSet<PublicKey>>`) that `follows` follows.
`follows` opens one live subscription for kind-3 events authored by the current `authors`,
with `fava.subscribe(..)` and no relay settings: routing decides where it asks, so with the outbox
router installed it reaches the authors' write relays. Its callback adds keys for newly selected event IDs and removes them
when those IDs leave the observation. Reading the returned `Live` derives the union.

`follows` uses live filters and requires an active Tokio runtime.

An empty `authors` set matches nothing, so no request goes out for it.

**Outside follows:** a newer kind-3 list for the same author, made in another app and arriving from
a relay routing reads, replaces the older list and moves the set.

**Lifetime:** `follows` never returns a handle to the `Subscription` it opens; the returned `Live`
alone keeps that subscription and its relay demand alive.

```rust
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::Fava;
use fava_follows::follows;
use fava_live::Value;
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{
    BoxFuture, RelayMessage, ClientMessage, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_router_app::AppRelays;
use fava_routing::Routers;
use fava_event_builder::{Draft, EventBuilder};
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
# struct TestWriter(mpsc::UnboundedSender<ClientMessage>);
# impl TransportWriter for TestWriter {
#     fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(message);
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
// The app's relays are a router: `follows` asks wherever routing sends a read.
fava.routing().install(Routers::new().with(AppRelays::new([relay])));

let viewer = TestAccount::new("viewer");
let followed = TestAccount::new("followed").public_key();
let viewers = Value::new(BTreeSet::from([viewer.public_key()]));

// The `Subscription` `follows` opens internally goes out of reach after this
// call; only `following` is kept.
let following = follows(&fava, viewers.live());
let mut changed = following.changes();

let connection = awaiting_connection.recv().await.unwrap();
let (writes, mut outbound) = mpsc::unbounded_channel();
let (incoming, received) = mpsc::channel(1);
assert!(
    connection
        .send(TransportSession { writer: Arc::new(TestWriter(writes)), incoming: received })
        .is_ok()
);
let subscription_id = match outbound.recv().await.unwrap() {
    ClientMessage::Req { subscription_id, .. } => subscription_id,
    message => panic!("expected a contact-list REQ, got {message:?}"),
};

// Still alive with no handle but `following` itself: the event below reaches it.
let list = EventBuilder::new().kind(Kind::CONTACT_LIST)
    .tag(Tag::parse(["p".to_owned(), followed.to_hex()]).unwrap())
    .created_at(Timestamp::from_secs(1))
    .finalize(viewer.public_key()).unwrap();
let list = viewer.sign(list).await;
incoming
    .send(Ok(RelayMessage::Event { subscription_id, event: list }))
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
# use fava::Fava;
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{
#     BoxFuture, RelayMessage, ClientMessage, Transport, TransportError, TransportSession,
#     TransportWriter,
# };
# use fava_router_app::AppRelays;
# use fava_routing::Routers;
# use fava_event_builder::{Draft, EventBuilder};
# use fava_test_support::TestAccount;
# use fava_primitives::{FilterSnapshot, RelayUrl, Tag, Timestamp};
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
# struct TestWriter(mpsc::UnboundedSender<ClientMessage>);
# impl TransportWriter for TestWriter {
#     fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(message);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("closed")) })
#     }
# }
use fava::{Filter, Subscription};
use fava_follows::follows;
use fava_live::Live;
use fava_primitives::{Kind, PublicKey};

fn notes_from_followed(
    fava: &Fava,
    viewer: PublicKey,
) -> (Live<BTreeSet<PublicKey>>, Subscription) {
    let following = follows(fava, viewer);
    // The live set goes straight into `authors`. An empty set matches nothing, so
    // no request goes out until the viewer follows someone.
    let filter = Filter::new().kinds(Kind::TEXT_NOTE).authors(following.clone());
    let notes = fava.subscribe(&filter).start();
    (following, notes)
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
fava.routing().install(Routers::new().with(AppRelays::new([relay])));

let viewer = TestAccount::new("viewer");
let (following, notes) = notes_from_followed(&fava, viewer.public_key());
let mut following_changes = following.changes();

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
    ClientMessage::Req { subscription_id, filters } => {
        assert_eq!(
            filters,
            vec![FilterSnapshot::new().kind(Kind::CONTACT_LIST).author(viewer.public_key())]
        );
        subscription_id
    }
    message => panic!("expected the contact-list REQ, got {message:?}"),
};

// Deliver a real contact list naming one followed key.
let followed = TestAccount::new("followed").public_key();
let list = EventBuilder::new().kind(Kind::CONTACT_LIST)
    .tag(Tag::parse(["p".to_owned(), followed.to_hex()]).unwrap())
    .created_at(Timestamp::from_secs(1))
    .finalize(viewer.public_key()).unwrap();
let list = viewer.sign(list).await;
incoming
    .send(Ok(RelayMessage::Event {
        subscription_id: contact_list_subscription_id,
        event: list,
    }))
    .await
    .unwrap();
following_changes.changed().await.unwrap();

// The followed set the notes subscription filters on now holds the key.
assert_eq!(*following.snapshot(), BTreeSet::from([followed]));
# drop(notes);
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
use fava_event_builder::{Draft, EventBuilder};
use fava_test_support::TestAccount;
use fava_primitives::{Kind, Tag};

let alice = TestAccount::new("alice").public_key();
let bob = TestAccount::new("bob").public_key();
let author = TestAccount::new("author").public_key();
let list: Event = EventBuilder::new().kind(Kind::CONTACT_LIST)
    .tag(Tag::public_key(alice))
    .tag(Tag::public_key(bob))
    .tag(Tag::public_key(alice)) // duplicates are kept, not deduplicated here
    .finalize(author).unwrap();
assert_eq!(followed_keys(&list), vec![alice, bob, alice]);

let note: Event = EventBuilder::new().kind(Kind::TEXT_NOTE).set_content("hello")
    .tag(Tag::public_key(alice))
    .finalize(author).unwrap();
assert!(followed_keys(&note).is_empty()); // wrong kind: no contact-list rows to read
```

## `FollowList`: building the next contact list

```text
pub struct FollowList(/* fava_nip51::List */);
impl FollowList {
    pub fn new() -> Self;
    pub fn follow(self, key: PublicKey) -> Self;
    pub fn unfollow(self, key: PublicKey) -> Self;
    pub async fn finalize(&self, signer: Option<&Arc<dyn Signer>>) -> Result<Event, fava_nip51::Error>;
}
impl From<&Event> for FollowList { .. }   // also From<Event>
impl Draft for FollowList { .. }          // created_at, tag and the other event-builder setters
```

`FollowList` is the typed kind-3 list of [`fava-nip51`](../fava-nip51/README.md). `new()` is the
empty list, the first contact list when none exists. `FollowList::from(&event)` edits an existing
one, normally the newest `Fava::query` returns; its content and every tag stay, in
order, including unreadable `p` rows, hinted rows and duplicate unrelated rows.

- `follow(key)` appends `["p", key]` at the end unless the list already has a row for `key`.
- `unfollow(key)` removes every row for `key`, hinted ones included.
- A row is "for `key`" when it is `["p", key]` or starts with those two values. The key is compared
  as lowercase hex text, the form NIP-01 writes; `followed_keys` and `follows` read only that form,
  so a row the edits cannot name is not a followed key either.
- `finalize(Some(&signer))` builds the unsigned kind-3 event authored by the signer's key (a
  `pubkey` set on the list wins) and publishing it is `Fava::publish`. Kind 3 is never
  encrypted: the signer only gives the author, and the edits are always public.

```rust
use std::sync::Arc;

use fava::Signer;
use fava_follows::{FollowList, followed_keys};
use fava_test_support::TestAccount;

# #[tokio::main]
# async fn main() {
let author = TestAccount::new("author");
let alice = TestAccount::new("alice").public_key();
let signer: Arc<dyn Signer> = author.signer();

// With `scope.signer()` in an app; here the signer is passed directly.
let first = FollowList::new().follow(alice).finalize(Some(&signer)).await.unwrap();
assert_eq!(followed_keys(&first), vec![alice]);

let next = FollowList::from(&first).unfollow(alice).finalize(Some(&signer)).await.unwrap();
assert!(followed_keys(&next).is_empty());
# }
```
