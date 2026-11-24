//! The crates used by the NIP-29 iPhone example.

pub use fava;
pub use fava_event_builder;
pub use fava_event_store_sqlite;
pub use fava_feed;
pub use fava_nip19;
pub use fava_primitives;
pub use fava_publications_store_json;
pub use fava_relay_pools;
pub use fava_signer_local;
pub use fava_simple_groups;
pub use fava_transport_websocket;

uniffi::setup_scaffolding!();
