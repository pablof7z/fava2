//! The Swift projection of this crate, compiled with the `uniffi` feature.

use std::sync::Arc;

use fava::PreparedRouter;
use fava_primitives::RelayUrl;

use crate::{OutboxRouter, OutboxRouterBuilder};

#[fava_uniffi::export]
impl OutboxRouterBuilder {
    /// Begins an outbox router for `FavaBuilder`'s router list, asking `indexers` for authors'
    /// relay lists: `OutboxRouter::builder(indexers)`.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(indexers: Vec<RelayUrl>) -> Arc<Self> {
        Arc::new(OutboxRouter::builder(indexers))
    }

    /// Limits an author's write relays for publications (`None`: every one).
    #[uniffi::method(name = "authorMaxWriteRelays")]
    fn uniffi_author_max_write_relays(&self, max: Option<u64>) -> Arc<Self> {
        Arc::new(
            self.clone()
                .author_max_write_relays(max.map(|max| usize::try_from(max).unwrap_or(usize::MAX))),
        )
    }

    /// Completes the router recipe for `FavaBuilder::routers`.
    #[uniffi::method(name = "build")]
    fn uniffi_build(&self) -> Arc<PreparedRouter> {
        Arc::new(self.clone().build())
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use fava::Fava;
    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay_pools::FavaRelayPools;
    use fava_transport_mock::MockTransport;

    use super::*;

    struct EmptyStore;
    impl PublicationStore for EmptyStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }
        fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn builder_step_returns_a_changed_copy_and_leaves_the_base_untouched() {
        let indexer = RelayUrl::parse("wss://indexer.example").unwrap();
        let base = OutboxRouterBuilder::uniffi_new(vec![indexer.clone()]);
        let limited = base.uniffi_author_max_write_relays(Some(2));

        let make_fava = |router: Arc<PreparedRouter>| {
            Fava::builder(
                EmptyStore,
                Arc::new(EventStore::new(MemoryStoreBackend::new(
                    NonZeroUsize::new(100).unwrap(),
                ))),
                FavaRelayPools::builder(Arc::new(MockTransport::new())),
            )
            .routers([PreparedRouter::clone(&router)])
            .build()
            .unwrap()
        };

        let plain = make_fava(base.uniffi_build());
        let capped = make_fava(limited.uniffi_build());
        assert_eq!(
            plain
                .router::<OutboxRouter>()
                .unwrap()
                .author_max_write_relays(),
            None
        );
        assert_eq!(
            capped
                .router::<OutboxRouter>()
                .unwrap()
                .author_max_write_relays(),
            Some(2)
        );
        assert!(
            capped
                .router::<OutboxRouter>()
                .unwrap()
                .relays()
                .snapshot()
                .contains(&indexer)
        );
    }
}
