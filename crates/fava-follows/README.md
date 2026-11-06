# fava-follows

Interprets NIP-02 contact-list events as a live set of followed public keys, and edits one with
`FollowList`. `follows` is the kind-3 spelling of a nested query: a few lines over `fava`'s
`flat_map`. `followed_keys` is a pure function over `fava_primitives::Event`. `FollowList` is the
kind-3 list of [`fava-nip51`](../fava-nip51/README.md) with `follow` and `unfollow`.

## `follows`: the followed keys as a query

```text
use fava_follows::FavaFollows;
fava.follows(authors: impl Values<PublicKey>) -> LiveQuery<PublicKey>
```

`FavaFollows` puts `follows` on `Fava`, so an app writes `fava.follows(authors)` and never passes
the `Fava` as an argument. `follows` is the kind-3 contact lists of `authors` `flat_map`ped by `followed_keys`:

```text
fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(authors)).flat_map(followed_keys)
```

Nothing about the set is special to kind 3: `fava` owns the nesting, the settings and the teardown
(see `fava`'s README, "Nested queries"), and `follows` only names the list and the mapping.

`authors` is anything `Filter::authors` takes: a key, an array, a `Vec` or a set of keys, or a
`Live` of keys (a `Live<Option<PublicKey>>` such as `fava.current_pubkey()`). An empty `authors`
set matches nothing, so no request goes out for it. `follows` chains no relay settings: the filter
that holds it passes its own, and routing decides the rest (with the outbox router installed it
reaches the authors' write relays).

Put it in a filter field, and that filter's subscription runs it with its own session and relay
settings:

```text
let notes = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(fava.follows(fava.current_pubkey())))
    .start();
```

`start()` it to read the set itself, for example on a "Following" screen:

```rust
# use std::sync::{Arc, Mutex};
# use fava::{Fava, Filter};
# use fava_follows::{FavaFollows, FollowList};
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use fava_primitives::{KIND_TEXT_NOTE, RelayUrl};
# use fava_test_support::TestAccount;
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
# struct NoTransport;
# impl Transport for NoTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no connection")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no document")) })
#     }
# }
# #[tokio::main]
# async fn main() {
# let fava = Fava::new(
#     MemoryStore::default(),
#     Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
#     fava_relay_pools::FavaRelayPools::builder(Arc::new(NoTransport)),
#     [],
# )
# .unwrap();
let viewer = TestAccount::new("viewer");
let followed = TestAccount::new("followed").public_key();
fava.log_in(viewer.signer());
fava.publish(FollowList::new().follow(followed)).start().unwrap();

let following = fava.follows(viewer.public_key()).start();
# let mut live = following.live();
# while live.snapshot().is_empty() { live.changed().await.unwrap(); }
assert_eq!(*following.live().snapshot(), [followed].into());

// The same query goes into a field of another filter; the notes subscription starts it.
let notes = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(fava.follows(viewer.public_key())))
    .start();
# drop(notes);
# }
```

**Outside follows:** a newer kind-3 list for the same author, made in another app and arriving from
a relay routing reads, replaces the older list and moves the set.

## `followed_keys`: reading one event's followed keys

```text
pub fn followed_keys(event: &Event) -> Vec<PublicKey>
```

A pure decode: every readable kind-3 `p` row's key, in the rows' order, keeping duplicates if the
event has any; any other kind yields an empty vec, since it names no contact-list rows at all. This
is the mapping `follows` gives `flat_map`.

```rust
use fava_primitives::Event;
use fava_follows::followed_keys;
use fava_event_builder::{Draft, EventBuilder};
use fava_test_support::TestAccount;
use fava_primitives::{KIND_CONTACT_LIST, KIND_TEXT_NOTE, Tag};

let alice = TestAccount::new("alice").public_key();
let bob = TestAccount::new("bob").public_key();
let author = TestAccount::new("author").public_key();
let list: Event = EventBuilder::new().kind(KIND_CONTACT_LIST)
    .tag(Tag::public_key(alice))
    .tag(Tag::public_key(bob))
    .tag(Tag::public_key(alice)) // duplicates are kept, not deduplicated here
    .finalize(author).unwrap();
assert_eq!(followed_keys(&list), vec![alice, bob, alice]);

let note: Event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello")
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
}
impl From<&Event> for FollowList { .. }   // also From<Event>
impl Draft for FollowList { .. }          // created_at, tag and the other event-builder setters
impl From<FollowList> for EventBuilder { .. }  // fava.publish(list) finalizes it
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
- `fava.publish(list).start()` publishes it: publishing finalizes the draft with the publishing
  session's key (a `pubkey` set on the list wins) and signs it. Kind 3 is never encrypted, so
  `FollowList` has no private edits.

```rust
use fava_event_builder::EventBuilder;
use fava_follows::{FollowList, followed_keys};
use fava_test_support::TestAccount;

let author = TestAccount::new("author").public_key();
let alice = TestAccount::new("alice").public_key();

// In an app this is `fava.publish(list).start()?`; finalized here to read the event back.
let first = EventBuilder::from(FollowList::new().follow(alice)).finalize(author).unwrap();
assert_eq!(followed_keys(&first), vec![alice]);

let next = EventBuilder::from(FollowList::from(&first).unfollow(alice)).finalize(author).unwrap();
assert!(followed_keys(&next).is_empty());
```

## Swift

With the `uniffi` feature `fava.follows(_:)` takes the values a filter's `authors` takes
(`.keys([PublicKey])`, `.live(fava.currentPubkey())` or another `.query(...)`) and returns the
same kind of value, which goes in a filter as it is:

```swift
Filter().kinds([1]).authors(fava.follows(.live(fava.currentPubkey())))
```

The generated function is `package`-visible and `swift/FavaFollows.swift` is the one public door
(see `fava-uniffi`).

`followed_keys` and `FollowList` are not projected. See
[Swift bindings](../../docs/specs/swift-bindings.md).
