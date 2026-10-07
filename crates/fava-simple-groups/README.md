# fava-simple-groups

NIP-29 simple groups for fava: group values and references, live group lists
and state, and management builders. A builder joins a group with the one
tagging door, `builder.tag_value(group)`.

A `SimpleGroup` is a non-empty string ID and a fixed collection of selected
hosts. Each host's state remains separate, identified by `SimpleGroupState.relay`.

## Live group lists and fixed group operations

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::{Filter, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let fava = Fava::builder(Stores { event_cache, publication_store: JsonPublicationStore::new("publications") })
#     .build()?;
use fava_simple_groups::{events_in, saved_by, state_of};

let me = fava.accounts().live().map(|a| a.current().into_iter().collect());
let follows = fava_follows::follows(&fava, me)?;
let groups = saved_by(&fava, follows)?; // Live<BTreeSet<SimpleGroup>>
let selected = groups.snapshot().as_ref().clone();
let states = state_of(&fava, selected.clone())?; // Live<Vec<SimpleGroupState>>
let notes = events_in(&fava, selected, Filter::new().kind(Kind::TextNote))?;
# Ok(())
# }
```

When the current account switches from Alice to Bob, `groups` updates to the
groups Bob's follows saved. The existing `states` and `notes` operations keep
their captured group set; start replacement operations from a new snapshot to
change their relay demand.

`state_of` counts kinds 39000 to 39005 only when the event's `d` tag is the
group id and its author is the `self` key in the host's current NIP-11
document. It asks only the captured hosts. A group whose host has no usable
key, or that has no state yet, is left out. The selected hosts' NIP-11
documents and both operations' results remain live. `events_in` shows matching
cached events from anywhere.

## Encode a shareable group address

```rust
# let host_key = nostr::prelude::Keys::generate().public_key();
use fava_simple_groups::{SimpleGroupReference, SimpleGroup};

let group = SimpleGroup::new("photos", ["wss://groups.example", "wss://other.example"])?;
let reference = SimpleGroupReference {
    group: group.clone(),
    relay_key: host_key,
    invite_code: Some("welcome-2026".into()),
};
let encoded = reference.encode().unwrap();
assert_eq!(SimpleGroupReference::decode(&encoded).unwrap().group, group);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The relay key in an address is a hint. The host's NIP-11 document gives the
current key.

## Publish to a group

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_simple_groups::SimpleGroup;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let fava = Fava::builder(Stores { event_cache, publication_store: JsonPublicationStore::new("publications") })
#     .build()?;
# let group = SimpleGroup::new("photos", ["wss://groups.example"])?;
use fava_publications::EventBuilderExt;
use fava_simple_groups::{edit_metadata, scope, MetadataEdit};

let builder = edit_metadata(&group, MetadataEdit {
    name: Some("Photography".into()),
    restricted: true,
    ..Default::default()
});
let event = builder.tag_value(group.clone())?;
fava.scoped(scope([&group])).publish(event)?;
# Ok(())
# }
```

`tag_value` adds the group's `h` tag to the unsigned event; adding the same
group twice adds two tags, as the app asked. `scope` supplies the
union of the groups' host relays as exclusive publication destinations, so routing
is bypassed. Calling `scope` with
no groups returns an empty exclusive relay set, and publishing under it is refused with
`PublishError::NoDeliveryPath`.

This crate keeps no state of its own. It opens subscriptions through `fava`
like any app. See [protocols](../../docs/specs/protocols.md).
