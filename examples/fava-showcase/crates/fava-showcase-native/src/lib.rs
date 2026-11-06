//! The native library of the iOS showcase: the crates the app lists to construct a `Fava` with a
//! SQLite cache, the WebSocket transport and the outbox router, show follows' notes and author
//! names, and publish. It has no code of its own.

pub use fava;
pub use fava_event_builder;
pub use fava_event_store_sqlite;
pub use fava_feed;
pub use fava_follows;
pub use fava_nip19;
pub use fava_primitives;
pub use fava_profile;
pub use fava_publications_store_json;
pub use fava_relay_pools;
pub use fava_router_fallback;
pub use fava_router_outbox;
pub use fava_signer_local;
pub use fava_transport_websocket;
pub use fava_uniffi;

uniffi::setup_scaffolding!();
