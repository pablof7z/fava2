//! Shared relay identity and reuse.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_model::EventInput;
use fava_live::{Live, Value};
use fava_primitives::RelayUrl;
use fava_relay::{Relay, Transport};

#[cfg(feature = "uniffi")]
mod uniffi;

/// Creates and retains one relay per URL, shared by clones.
#[derive(Clone)]
pub struct FavaRelayPools {
    inner: Arc<Inner>,
}

struct Inner {
    transport: Arc<dyn Transport>,
    input: EventInput,
    req_debounce: Duration,
    relays: Value<Arc<RelayMap>>,
    /// Serializes creation so two lookups of one key share one relay.
    creating: Mutex<()>,
}

/// Every relay a pool holds, keyed by URL. Equal URLs share one `Relay`.
pub type RelayMap = BTreeMap<RelayUrl, Relay>;

/// A pool's configuration, completed by [`build`](Self::build) when `Fava::new` assembles. It
/// holds the transport and the setup choices, and nothing else.
///
/// ```text
/// let pool = FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60));
/// ```
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct FavaRelayPoolsBuilder {
    transport: Arc<dyn Transport>,
    req_debounce: Duration,
}

impl FavaRelayPoolsBuilder {
    /// How long each relay holds new subscriptions for others to join before it writes them
    /// (default [`fava_relay::DEFAULT_REQ_DEBOUNCE`], 5 ms). The first waiting subscription sets
    /// the deadline. Zero writes at once; any larger value, such as a minute, delays every new
    /// subscription's `REQ` that long.
    #[must_use]
    pub fn req_debounce(mut self, req_debounce: Duration) -> Self {
        self.req_debounce = req_debounce;
        self
    }

    /// Completes the pool with the event input of the `Fava` being assembled. Each relay applies
    /// its `EOSE` through `input.settled`, after the events it sent before it.
    pub fn build(self, input: EventInput) -> FavaRelayPools {
        FavaRelayPools {
            inner: Arc::new(Inner {
                transport: self.transport,
                input,
                req_debounce: self.req_debounce,
                relays: Value::new(Arc::new(BTreeMap::new())),
                creating: Mutex::new(()),
            }),
        }
    }
}

impl FavaRelayPools {
    /// Begins a pool over `transport`, which supplies every relay's connection. `Fava::new` takes
    /// the builder and completes it.
    pub fn builder(transport: Arc<dyn Transport>) -> FavaRelayPoolsBuilder {
        FavaRelayPoolsBuilder {
            transport,
            req_debounce: fava_relay::DEFAULT_REQ_DEBOUNCE,
        }
    }

    /// Every relay this pool holds, keyed by URL. It
    /// grows as `relay` creates relays and never shrinks. Reading it creates
    /// nothing.
    pub fn relays(&self) -> Live<Arc<RelayMap>> {
        self.inner.relays.live()
    }

    /// How many REQs are open across every relay of this pool, live: the sum of each relay's
    /// [`Relay::subscriptions`], including relays created later. Reading it creates no demand.
    pub fn open_requests(&self) -> Live<usize> {
        self.inner
            .relays
            .live()
            .map(|relays| {
                relays
                    .values()
                    .map(Relay::subscriptions)
                    .collect::<Vec<_>>()
            })
            .all()
            .map(|lists| lists.iter().map(|list| list.len()).sum())
    }

    /// Returns the relay for this URL, creating it on first use.
    /// Creation requires a Tokio runtime; requests and sends own connection demand.
    pub fn relay(&self, url: RelayUrl) -> Relay {
        let _creating = self
            .inner
            .creating
            .lock()
            .expect("relay registry lock poisoned");
        let held = self.inner.relays.snapshot();
        if let Some(relay) = held.get(&url) {
            return relay.clone();
        }
        let relay = Relay::with_req_debounce(
            url.clone(),
            Arc::clone(&self.inner.transport),
            self.inner.input.clone(),
            self.inner.req_debounce,
        );
        let mut grown = RelayMap::clone(&held);
        grown.insert(url, relay.clone());
        let _ = self.inner.relays.set(Arc::new(grown));
        relay
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::{BoxFuture, TransportError, TransportSession};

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
        FavaRelayPools::builder(Arc::new(IdleTransport)).build(EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        })
    }

    #[tokio::test]
    async fn clones_reuse_a_url_across_idle_periods() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let relay = pools.relay(url.clone());
        let state = relay.connection();
        drop(relay);
        tokio::task::yield_now().await;

        let reused = pools.clone().relay(url);
        assert!(state.ptr_eq(&reused.connection()));
        assert_eq!(*state.snapshot(), fava_relay::Connection::Disconnected);
    }

    #[tokio::test]
    async fn relays_lists_created_relays_and_reading_creates_none() {
        let pools = registry();
        let mut relays = pools.relays();
        assert!(relays.snapshot().is_empty());

        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let first = pools.relay(url.clone());
        relays.changed().await.unwrap();
        assert_eq!(
            relays.snapshot().keys().cloned().collect::<Vec<_>>(),
            vec![url.clone()]
        );

        // A repeat lookup and a read publish nothing new.
        let again = pools.clone().relay(url.clone());
        assert!(first.connection().ptr_eq(&again.connection()));
        let revision = relays.revision();
        let _ = pools.relays().snapshot();
        assert_eq!(relays.revision(), revision);
    }

    struct SilentTransport;

    impl Transport for SilentTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            Box::pin(std::future::pending())
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn open_requests_counts_the_reqs_of_every_relay_and_falls_when_they_close() {
        let pools = FavaRelayPools::builder(Arc::new(SilentTransport)).build(EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        });
        let open = pools.open_requests();
        assert_eq!(*open.snapshot(), 0);

        let filters = |kind| vec![fava_primitives::FilterSnapshot::new().kind(kind)];
        let first = pools.relay(RelayUrl::parse("wss://a.example").unwrap());
        let second = pools.relay(RelayUrl::parse("wss://b.example").unwrap());
        let ungrouped = || fava_relay::ReqOptions {
            groupable: false,
            ..Default::default()
        };
        let a = first.request(filters(1), ungrouped());
        let a_too = first.request(filters(2), ungrouped());
        let b = second.request(filters(1), ungrouped());
        assert_eq!(*open.snapshot(), 3);

        drop((a, b));
        drop(a_too);
        tokio::task::yield_now().await;
        assert_eq!(*open.snapshot(), 0);
    }

    #[tokio::test]
    async fn relays_keeps_a_relay_after_every_handle_is_dropped() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        drop(pools.relay(url.clone()));
        tokio::task::yield_now().await;
        assert!(pools.relays().snapshot().contains_key(&url));
    }

    #[tokio::test]
    async fn urls_and_registries_have_distinct_identity() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let state = pools.relay(url.clone()).connection();

        assert!(
            !state.ptr_eq(
                &pools
                    .relay(RelayUrl::parse("wss://other.example").unwrap())
                    .connection()
            )
        );
        assert!(!state.ptr_eq(&registry().relay(url).connection()));
    }
}
