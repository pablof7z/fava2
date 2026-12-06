//! The native library of the Swift app-flow test: the crates an app lists to construct a `Fava`
//! with a SQLite cache, the WebSocket transport and the outbox router, log in with a local key,
//! show a feed and its authors' names, and publish.

pub use fava;
pub use fava_blossom;
pub use fava_event_builder;
pub use fava_event_store_sqlite;
pub use fava_feed;
pub use fava_follows;
pub use fava_nip19;
pub use fava_primitives;
pub use fava_profile;
pub use fava_publications_store_json;
pub use fava_relay_pools;
pub use fava_router_app;
pub use fava_router_fallback;
pub use fava_router_outbox;
pub use fava_signer_local;
pub use fava_simple_groups;
pub use fava_transport_websocket;
pub use fava_uniffi;

uniffi::setup_scaffolding!();

/// The feed's whole list, newest first, read once. The tests compare `FeedRows` against it; it is
/// not product API: an app applies the feed's steps (`FeedRows`) and never reads the list whole.
#[fava_uniffi::export(name = "listOfFeed")]
fn list_of_feed(
    feed: &std::sync::Arc<fava_feed::Feed>,
) -> Vec<std::sync::Arc<fava_primitives::Event>> {
    feed.events().snapshot().as_ref().clone()
}

/// Builds and signs a test event with arbitrary tag rows. Fixture-only helper for
/// `SimpleGroupStateTests`, not product API.
#[fava_uniffi::export(name = "signTestEvent")]
async fn sign_test_event(
    signer: &std::sync::Arc<fava_signer_local::LocalSigner>,
    kind: u16,
    created_at: fava_primitives::Timestamp,
    tags: Vec<Vec<String>>,
    content: String,
) -> std::sync::Arc<fava_primitives::Event> {
    use fava::Signer;
    use fava_event_builder::EventBuilder;
    use fava_primitives::Tag;

    let mut builder = EventBuilder::new()
        .kind(kind)
        .created_at(created_at)
        .set_content(content);
    for row in tags {
        if let Ok(tag) = Tag::parse(row) {
            builder = builder.tag(tag);
        }
    }
    let mut event = builder
        .finalize(signer.public_key())
        .expect("test event finalizes");
    event.sig = Some(signer.signature(&event).await.expect("test event signs"));
    std::sync::Arc::new(event)
}
