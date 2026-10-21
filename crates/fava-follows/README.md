# fava-follows

Interprets NIP-02 contact-list events as a live set of followed public keys, and builds the
`EventBuilder`s to add or remove keys from one. This crate owns no state of its own: `follows`
reads through whatever `Scoped` it's given, which is where event selection, replacement and
subscription lifetime actually live (in `fava`); `followed_keys`, `follow` and `unfollow` are pure
functions over the ordinary `fava-event-model` `Event`, with no I/O and no owned state either.

## `follows`: a live set of followed keys

```text
pub fn follows(scope: &Scoped, authors: Live<BTreeSet<PublicKey>>) -> Live<BTreeSet<PublicKey>>
```

`follows` opens one live subscription for kind-3 events authored by the current `authors` set,
through the given `Scoped`, and maps its event bodies into the union of every followed key found across
them. It holds no state of its own beyond that mapping: the subscription's relay demand, its
observation, and when either stops, are entirely `fava`'s (specifically `fava-subscriptions`')
concern, not this crate's.

`follows` always calls `scope.subscribe(FilterInput::live(..))` internally — never a fixed request — so
it always needs an active Tokio runtime around it, with no exception: it spawns a background
refresh task every time, unlike a plain `Scoped::subscribe` call with fixed filters under a
non-router scope (see `fava-subscriptions`' README).

`authors` changing — to a different, non-empty set, or to empty — refilters that same
subscription, never opening a second one: a new contact-list request for the new authors replaces
the old one (see `fava-subscriptions`' README for the exact no-gap replacement guarantee). An empty
`authors` set is handled explicitly, not as an accidental edge case: `follows` requests with zero
filters rather than one that matches nothing, which (per `fava-subscriptions`) means no relay demand
at all — the underlying REQ is released, not just left asking for nothing — and the returned set is
empty until `authors` becomes non-empty again.

**Lifetime:** `follows` never returns a handle to the `Subscription` it opens — only the derived
`Live<BTreeSet<PublicKey>>` computed from its event bodies. That derived `Live` is produced by
`fava_live::Live::map`, and a mapped view retains whatever its source view retained (verified by
reading `fava-live`'s `Live::clone`/`Live::map`/`keep_alive`: a derived view's closures
hold a clone of its source view, and cloning a view preserves any retention already attached to it).
`Subscription::events()` — what `follows` calls internally — already retains the subscription via
`keep_alive` (see `fava-subscriptions`' README); that retention survives being cloned into
the derived view `follows` returns. In practice this means: the `Live<BTreeSet<PublicKey>>` that
`follows` hands back keeps the underlying subscription (and its relay demand) alive on its own —
holding onto it is enough; there is no separate subscription handle a caller needs to keep alive
alongside it, and no leak from discarding one.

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
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Tag, Timestamp};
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
#[derive(Clone)]
struct TestTransport {
    connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
}
impl Transport for TestTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let connects = self.connects.clone();
        Box::pin(async move {
            let (session, opened) = oneshot::channel();
            connects.send(session).map_err(|_| TransportError::new("stopped"))?;
            opened.await.map_err(|_| TransportError::new("refused"))
        })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Ok(None) })
    }
}
struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);
impl TransportWriter for TestWriter {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(frame);
        Box::pin(async move { sent.map_err(|_| TransportError::new("closed")) })
    }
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
        exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
        ..Default::default()
    },
    ..Default::default()
});

let viewer = Keys::generate();
let followed = Keys::generate().public_key();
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
let list = EventBuilder::new(Kind::ContactList, "")
    .tag(Tag::parse(["p".to_owned(), followed.to_hex()]).unwrap())
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&viewer)
    .unwrap();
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
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, RelayUrl, Tag, Timestamp};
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
use nostr::prelude::{Filter, Kind, PublicKey};

fn notes_from_followed(scope: &Scoped, viewer: PublicKey) -> Subscription {
    let following = follows(scope, Live::fixed(BTreeSet::from([viewer])));
    // Zero filters when nothing is followed yet — the same idiom `follows`
    // itself uses — not `authors([])`, which would be an unrestricted "any
    // author" request rather than "no author matches".
    let filters = following.map(|authors| {
        (!authors.is_empty())
            .then(|| {
                vec![Filter::new()
                    .kind(Kind::TextNote)
                    .authors(authors.iter().copied())]
            })
            .unwrap_or_default()
    });
    scope.subscribe(FilterInput::live(filters))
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

let viewer = Keys::generate();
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
            vec![Filter::new().kind(Kind::ContactList).author(viewer.public_key())]
        );
        subscription_id
    }
    frame => panic!("expected the contact-list REQ, got {frame:?}"),
};
assert!(notes.requests().snapshot().is_empty());

// Deliver a real contact list naming one followed key.
let followed = Keys::generate().public_key();
let mut notes_demand_changes = notes.requests().changes();
let list = EventBuilder::new(Kind::ContactList, "")
    .tag(Tag::parse(["p".to_owned(), followed.to_hex()]).unwrap())
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&viewer)
    .unwrap();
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
        assert_eq!(filters, vec![Filter::new().kind(Kind::TextNote).author(followed)]);
    }
    frame => panic!("expected the notes REQ for the followed author, got {frame:?}"),
}
let notes_demands = notes.requests().snapshot();
assert_eq!(notes_demands.len(), 1);
assert_eq!(notes_demands[0].relay, relay);
# }
```

`following` is itself a `Live` input to a second `map`, which becomes the live filters of a second
subscription (the notes feed) — so a change to the viewer's contact list flows through two layers of
refiltering, proven above: the contact-list subscription re-selects, `following` recomputes, and the
notes subscription refilters and moves its own relay demand to the new author set. What stays the
same through all of that is the `notes` `Subscription` *handle* — the Rust value this function
returns, and the retained registration behind it — not any wire-level NIP-01 subscription id: that
id does change on a filter change, the same replacement-`Req`/new-id/old-id-closed mechanism
`fava-subscriptions`' README already describes. `Live::fixed` here means the viewer never changes in
this helper; using `follows(scope, viewers_live)` with a genuinely live `authors` (as in the example
above) makes the viewer itself changeable too.

## `followed_keys`: reading one event's followed keys

```text
pub fn followed_keys(event: &Event) -> Vec<PublicKey>
```

A pure decode: every readable kind-3 `p` row's key, in the rows' order, keeping duplicates if the
event has any; any other kind yields an empty vec, since it names no contact-list rows at all. This
is what `follows` itself calls internally to turn one selected record into keys before folding them
into the union; it takes no scope and reads nothing live, so it's equally usable on an event read
any other way (a one-shot `Scoped::query`, a relay fetch done elsewhere, a stored event).

```rust
use fava_event_model::Event;
use fava_follows::followed_keys;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag};

let alice = Keys::generate().public_key();
let bob = Keys::generate().public_key();
let list: Event = EventBuilder::new(Kind::ContactList, "")
    .tag(Tag::public_key(alice))
    .tag(Tag::public_key(bob))
    .tag(Tag::public_key(alice)) // duplicates are kept, not deduplicated here
    .finalize(&Keys::generate())
    .unwrap()
    .into();
assert_eq!(followed_keys(&list), vec![alice, bob, alice]);

let note: Event = EventBuilder::new(Kind::TextNote, "hello")
    .tag(Tag::public_key(alice))
    .finalize(&Keys::generate())
    .unwrap()
    .into();
assert!(followed_keys(&note).is_empty()); // wrong kind: no contact-list rows to read
```

## `follow` and `unfollow`: building the next contact list

```text
pub fn follow(base: Option<&Event>, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder
pub fn unfollow(base: &Event, keys: impl IntoIterator<Item = PublicKey>) -> EventBuilder
```

Both are pure builders over `base`'s existing content and tags — never a scope, never a relay,
never a signature. `follow` with `base: None` starts a fresh, empty kind-3 list; with a `base`, it
preserves that event's content and every one of its tags, *in order*, including rows this crate
can't itself read (malformed `p` rows, hinted ones, unrelated tag kinds), and appends each of `keys`
that isn't already in the base's *readable* set, once each, at the end — so passing an
already-followed key, or the same key twice, never produces a duplicate append. `unfollow` removes
only the readable `p` rows matching `keys`, preserving every other row (malformed, hinted, unrelated)
and the original order, including the case where removing the last key leaves an otherwise-unchanged,
now-empty-of-follows list.

Neither function signs, selects which base to start from, or rebases onto a newer list discovered
later — an app resolves "what's the current list" and "whose key is this really" itself (typically
via `follows`/`followed_keys` above, or a direct `Scoped::query`), then signs and publishes the
returned builder through the ordinary `Scoped::sign`/`Scoped::publish` path from `fava`, the same
way it would for any other event this crate knows nothing about.

```rust
use fava_event_model::Event;
use fava_follows::{follow, followed_keys, unfollow};
use nostr::prelude::{FinalizeEvent, Keys, PublicKey};

fn toggle_follow(base: Option<&Event>, target: PublicKey, signer: &Keys, now_following: bool) -> Event {
    let builder = if now_following {
        follow(base, [target])
    } else {
        unfollow(base.expect("unfollowing requires an existing list"), [target])
    };
    builder.finalize(signer).unwrap().into()
}

let signer = Keys::generate();
let alice = Keys::generate().public_key();

let followed = toggle_follow(None, alice, &signer, true);
assert_eq!(followed_keys(&followed), vec![alice]);

let unfollowed = toggle_follow(Some(&followed), alice, &signer, false);
assert!(followed_keys(&unfollowed).is_empty());
```
