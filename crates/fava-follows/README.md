# fava-follows

NIP-02 follow lists as live values, and edits that keep the rest of a list.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::Keys;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let fava = Fava::builder(Stores { event_cache, publication_store: JsonPublicationStore::new("publications") })
#     .build()?;
# let dave = Keys::generate().public_key();
use std::collections::BTreeSet;
use fava_follows::{follow, follow_lists, follows};

// The current account as a live set.
let me = fava.accounts().live().map(|a| a.current().into_iter().collect::<BTreeSet<_>>());

// The keys the current account follows, following every change.
let following = follows(&fava, me.clone())?;

// Alice's current list, including a local all-zero-signature Event, to edit it.
let lists = follow_lists(&fava, me)?;
let list = lists.live().snapshot().events.values().next().cloned();
fava.publish(follow(list.as_ref(), [dave]))?;
# Ok(())
# }
```

- `follows` changes when a list changes and when `authors` changes. An
  all-zero-signature list from a retained publication contributes trusted
  `Source::Local` immediately, so following Dave while offline shows Dave in
  the set straight away. The all-zero signature means signing remains.
- Malformed `p` rows are ignored. `followed_keys(event)` reads only kind-3
  events, so an ordinary `p` mention never becomes a follow.
- `follow` and `unfollow` take the current list as an `EventRecord` and keep its
  content, unreadable rows and unrelated tags. `follow` takes `None` when no list
  exists and starts from an empty kind-3 event. An edit of a list is stamped
  `max(now, list.created_at + 1)`, so it wins over that list even in the same
  second; a new list has no timestamp and publishing sets it.

This crate keeps no state. It opens subscriptions through `fava` like any app.
