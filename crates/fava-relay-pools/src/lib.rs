//! Shared relay identity and reuse.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_event_model::EventCallback;
use fava_primitives::{PublicKey, RelayUrl};
use fava_relay::{Relay, Transport};

/// Creates and retains one relay per URL and required account, shared by clones.
#[derive(Clone)]
pub struct FavaRelayPools {
    inner: Arc<Inner>,
}

struct Inner {
    transport: Arc<dyn Transport>,
    on_record: EventCallback,
    relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>>,
}

impl FavaRelayPools {
    /// Supplies transport and accepted-event delivery for every relay created here.
    pub fn new(transport: Arc<dyn Transport>, on_record: EventCallback) -> Self {
        Self {
            inner: Arc::new(Inner {
                transport,
                on_record,
                relays: Mutex::new(BTreeMap::new()),
            }),
        }
    }

    /// Returns the relay for this exact key, creating it on first use.
    /// Creation requires a Tokio runtime; requests and sends own connection demand.
    pub fn relay(&self, url: RelayUrl, required_account: Option<PublicKey>) -> Relay {
        self.inner
            .relays
            .lock()
            .expect("relay registry lock poisoned")
            .entry((url.clone(), required_account))
            .or_insert_with(|| {
                Relay::new(
                    url,
                    Arc::clone(&self.inner.transport),
                    Arc::clone(&self.inner.on_record),
                )
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::{BoxFuture, TransportError, TransportSession};
    use fava_test_support::TestAccount;

    struct IdleTransport;

    impl Transport for IdleTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            panic!("registry lookup must not connect")
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            panic!("registry lookup must not fetch a document")
        }
    }

    fn registry() -> FavaRelayPools {
        FavaRelayPools::new(Arc::new(IdleTransport), Arc::new(|_| {}))
    }

    #[tokio::test]
    async fn clones_reuse_exact_keys_across_idle_periods() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let account = Some(TestAccount::new("alice").public_key());
        let relay = pools.relay(url.clone(), account);
        let state = relay.connected();
        drop(relay);
        tokio::task::yield_now().await;

        let reused = pools.clone().relay(url, account);
        assert!(state.ptr_eq(&reused.connected()));
        assert!(!*state.snapshot());
    }

    #[tokio::test]
    async fn urls_accounts_and_registries_have_distinct_identity() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let account = TestAccount::new("alice").public_key();
        let other_account = TestAccount::new("bob").public_key();
        let state = pools.relay(url.clone(), Some(account)).connected();

        assert!(!state.ptr_eq(&pools.relay(url.clone(), None).connected()));
        assert!(!state.ptr_eq(&pools.relay(url.clone(), Some(other_account)).connected()));
        assert!(
            !state.ptr_eq(
                &pools
                    .relay(
                        RelayUrl::parse("wss://other.example").unwrap(),
                        Some(account)
                    )
                    .connected()
            )
        );
        assert!(!state.ptr_eq(&registry().relay(url, Some(account)).connected()));
    }
}
