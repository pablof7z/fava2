//! Shared relay identity and reuse.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_event_model::{EventCallback, EventSettledCallback};
use fava_live::{Live, Value};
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
    settled: EventSettledCallback,
    relays: Value<Arc<RelayMap>>,
    /// Serializes creation so two lookups of one key share one relay.
    creating: Mutex<()>,
}

/// Every relay a pool holds. The key is the relay URL and the account the relay is required to
/// authenticate as; `None` is a relay with no required account. Equal keys share one `Relay`;
/// the same URL under different accounts, or under `None`, is a separate `Relay` each.
pub type RelayMap = BTreeMap<(RelayUrl, Option<PublicKey>), Relay>;

impl FavaRelayPools {
    /// Supplies transport and accepted-event delivery for every relay created here. `settled`
    /// orders each relay's `EOSE` after the events it sent before it
    /// ([`Relay::order_progress_after_events`]).
    pub fn new(
        transport: Arc<dyn Transport>,
        on_record: EventCallback,
        settled: EventSettledCallback,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                transport,
                on_record,
                settled,
                relays: Value::new(Arc::new(BTreeMap::new())),
                creating: Mutex::new(()),
            }),
        }
    }

    /// Every relay this pool holds, keyed by URL and required account. It
    /// grows as `relay` creates relays and never shrinks. Reading it creates
    /// nothing.
    pub fn relays(&self) -> Live<Arc<RelayMap>> {
        self.inner.relays.live()
    }

    /// Returns the relay for this exact key, creating it on first use.
    /// Creation requires a Tokio runtime; requests and sends own connection demand.
    pub fn relay(&self, url: RelayUrl, required_account: Option<PublicKey>) -> Relay {
        let _creating = self
            .inner
            .creating
            .lock()
            .expect("relay registry lock poisoned");
        let key = (url.clone(), required_account);
        let held = self.inner.relays.snapshot();
        if let Some(relay) = held.get(&key) {
            return relay.clone();
        }
        let relay = Relay::new(
            url,
            Arc::clone(&self.inner.transport),
            Arc::clone(&self.inner.on_record),
        );
        relay.order_progress_after_events(Arc::clone(&self.inner.settled));
        let mut grown = RelayMap::clone(&held);
        grown.insert(key, relay.clone());
        let _ = self.inner.relays.set(Arc::new(grown));
        relay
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
        FavaRelayPools::new(
            Arc::new(IdleTransport),
            Arc::new(|_| {}),
            Arc::new(|task| task()),
        )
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
    async fn relays_lists_created_relays_and_reading_creates_none() {
        let pools = registry();
        let mut relays = pools.relays();
        assert!(relays.snapshot().is_empty());

        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let account = TestAccount::new("alice").public_key();
        let first = pools.relay(url.clone(), Some(account));
        relays.changed().await.unwrap();
        assert_eq!(
            relays.snapshot().keys().cloned().collect::<Vec<_>>(),
            vec![(url.clone(), Some(account))]
        );

        // A repeat lookup and a read publish nothing new.
        let again = pools.clone().relay(url.clone(), Some(account));
        assert!(first.connected().ptr_eq(&again.connected()));
        let revision = relays.revision();
        let _ = pools.relays().snapshot();
        assert_eq!(relays.revision(), revision);

        pools.relay(url.clone(), None);
        relays.changed().await.unwrap();
        assert_eq!(relays.snapshot().len(), 2);
        assert!(
            relays.snapshot()[&(url, Some(account))]
                .connected()
                .ptr_eq(&first.connected())
        );
    }

    #[tokio::test]
    async fn relays_keeps_a_relay_after_every_handle_is_dropped() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        drop(pools.relay(url.clone(), None));
        tokio::task::yield_now().await;
        assert!(pools.relays().snapshot().contains_key(&(url, None)));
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
