# fava-publications-redb

`fava-publications-redb` is the redb persistence backend for the complete
`fava-publications` owner level. It persists accepted local intent without
reimplementing signing, routing, or delivery policy.

## Responsibilities and owned state

The crate owns one redb table holding the opaque encoded
`PublicationStoreState` and commits its replacement value with immediate
durability. It has no independent publication projection, retry loop, or
event interpretation.

## Assemble Publications with a durable store

```rust
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let dir = std::env::temp_dir().join(format!("fava-publications-redb-readme-{}", std::process::id()));
# std::fs::create_dir_all(&dir)?;
# std::env::set_current_dir(&dir)?;
# let (transport, _control) = fava_relay::channel_transport::ChannelTransport::new();
use fava_accounts::Accounts;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{Publications, default_done_when};
use fava_publications_redb::RedbPublicationStore;
use fava_relay::Relay;
use fava_relay_pools::RelayPool;
use fava_routing::Routing;

let store = RedbPublicationStore::create("publications.redb")?;
let event_store: SqliteEventStore =
    SqliteEventStore::create("events.sqlite", Default::default())?;
let events = Events::new(event_store);
let relays = RelayPool::new({
    let events = events.clone();
    move |url| Relay::new(url, transport.clone(), events.clone())
});
let publications = Publications::new(store, Accounts::new(), events, relays, Routing::new(), default_done_when)?;

assert_eq!(publications.current().revision(), 0);
# std::fs::remove_dir_all(&dir)?;
# Ok(())
# }
```

After publishing through this owner, reopen the same path with
`RedbPublicationStore::open` and construct `Publications` again to recover its
durable publication identities and their exact retained Events.

## Boundary

The backend stores complete owner state supplied by Publications. It does not
turn an indeterminate redb write into an aborted publication, and it does not
contact relays. The opaque state includes the publication-level stopped fact,
so a stopped publication reopens terminal with the same retained event,
destinations, and relay answers and starts no delivery work.
