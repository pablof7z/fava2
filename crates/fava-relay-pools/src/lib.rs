//! Stable URL membership for relays. Protocol execution remains owned by
//! [`fava_relay::Relay`].
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_relay::Relay;
use nostr::prelude::{PublicKey, RelayUrl};

struct State {
    stopped: bool,
    relays: BTreeMap<(RelayUrl, Option<PublicKey>), Relay>,
}

/// The app's stable set of `(URL, required account)` relay identities.
#[derive(Clone)]
pub struct RelayPool {
    create: Arc<dyn Fn(RelayUrl) -> Relay + Send + Sync>,
    state: Arc<Mutex<State>>,
}

impl RelayPool {
    /// Makes a pool whose construction operation receives only the missing
    /// relay URL. Captured assembly dependencies remain opaque to the pool.
    pub fn new(create: impl Fn(RelayUrl) -> Relay + Send + Sync + 'static) -> Self {
        Self {
            create: Arc::new(create),
            state: Arc::new(Mutex::new(State {
                stopped: false,
                relays: BTreeMap::new(),
            })),
        }
    }

    /// Returns the stable relay for `url` without a required account.
    ///
    /// Panics after shutdown; use [`Self::try_relay`] when acquisition races
    /// with owner teardown.
    pub fn relay(&self, url: RelayUrl) -> Relay {
        self.try_relay_for(url, None)
            .expect("relay acquisition after pool shutdown")
    }

    /// Returns the stable relay connection identity for one URL and optional
    /// required read-authentication account.
    pub fn relay_for(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay {
        self.try_relay_for(url, account)
            .expect("relay acquisition after pool shutdown")
    }

    /// Returns the stable relay for `url` without a required account, or
    /// `None` after pool shutdown.
    pub fn try_relay(&self, url: RelayUrl) -> Option<Relay> {
        self.try_relay_for(url, None)
    }

    pub fn try_relay_for(&self, url: RelayUrl, account: Option<PublicKey>) -> Option<Relay> {
        let mut state = self.state.lock().expect("relay pool poisoned");
        if state.stopped {
            return None;
        }
        let key = (url.clone(), account);
        if let Some(relay) = state.relays.get(&key) {
            return Some(relay.clone());
        }
        let relay = match account {
            Some(account) => (self.create)(url).requiring_account(account),
            None => (self.create)(url),
        };
        state.relays.insert(key, relay.clone());
        Some(relay)
    }

    /// Refuses new acquisition, stops every retained relay, and waits for all
    /// relay-owned work to finish.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        let relays = {
            let mut state = self.state.lock().expect("relay pool poisoned");
            state.stopped = true;
            state.relays.values().cloned().collect::<Vec<_>>()
        };
        let shutdowns = relays
            .into_iter()
            .map(|relay| relay.shutdown())
            .collect::<Vec<_>>();
        async move {
            for shutdown in shutdowns {
                shutdown.await;
            }
        }
    }

    pub fn is_shutdown(&self) -> bool {
        self.state.lock().expect("relay pool poisoned").stopped
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier};
    use std::time::Duration;

    use fava_event_model::SystemClock;
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::Events;
    use fava_relay::channel_transport::ChannelTransport;
    use fava_relay::{DocumentResult, OutboundFrame, Relay};
    use nostr::prelude::{Filter, Kind, RelayUrl};

    use super::RelayPool;

    const BOUND: Duration = Duration::from_secs(2);

    #[tokio::test]
    async fn one_stable_relay_survives_connection_demand() {
        let (transport, mut control) = ChannelTransport::new();
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(":memory:", SystemClock).unwrap());
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let url = RelayUrl::parse("wss://relay.example").unwrap();

        let first = pool.relay(url.clone());
        let document = first.nip11();
        let request = tokio::time::timeout(BOUND, control.documents.recv())
            .await
            .unwrap()
            .unwrap();
        request.complete(DocumentResult::Missing);
        while document.snapshot().is_none() {
            tokio::task::yield_now().await;
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(50), control.connects.recv())
                .await
                .is_err()
        );
        let second = pool.relay(url.clone());
        let req = second.req([Filter::new().kind(Kind::TextNote)]);
        let mut connection = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();
        let write = tokio::time::timeout(BOUND, connection.writes.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(write.frame, OutboundFrame::Req { .. }));
        write.complete();

        drop(req);
        tokio::time::timeout(BOUND, &mut connection.closed)
            .await
            .expect("final demand did not close the connection")
            .ok();
        assert!(first.is_same(&second));
        assert!(document.snapshot().is_some());

        pool.shutdown().await;
        assert!(pool.try_relay(url).is_none());
        assert!(first.connected().is_closed());
        assert!(document.is_closed());
    }

    #[test]
    fn concurrent_same_url_acquisition_constructs_once() {
        let (transport, _) = ChannelTransport::new();
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(":memory:", SystemClock).unwrap());
        let created = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let created_for_pool = Arc::clone(&created);
        let pool = RelayPool::new(move |url| {
            created_for_pool.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Relay::new(url, transport.clone(), events.clone())
        });
        let barrier = Arc::new(Barrier::new(16));
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let handles: Vec<_> = (0..16)
            .map(|_| {
                let pool = pool.clone();
                let barrier = Arc::clone(&barrier);
                let url = url.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    pool.relay(url)
                })
            })
            .collect();
        let relays: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(created.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(relays.iter().all(|relay| relay.is_same(&relays[0])));
    }

    #[tokio::test]
    async fn one_relays_final_demand_does_not_close_another() {
        let (transport, mut control) = ChannelTransport::new();
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(":memory:", SystemClock).unwrap());
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let first = pool.relay(RelayUrl::parse("wss://one.example").unwrap());
        let second = pool.relay(RelayUrl::parse("wss://two.example").unwrap());
        let first_demand = first.connect();
        let mut first_connection = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();
        let second_demand = second.connect();
        let mut second_connection = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();

        drop(first_demand);
        tokio::time::timeout(BOUND, &mut first_connection.closed)
            .await
            .expect("first relay did not close")
            .ok();
        assert!(second_connection.closed.try_recv().is_err());
        drop(second_demand);
        tokio::time::timeout(BOUND, &mut second_connection.closed)
            .await
            .expect("second relay did not close")
            .ok();
        pool.shutdown().await;
    }

    #[test]
    fn required_accounts_have_distinct_stable_relay_identities() {
        let (transport, _) = ChannelTransport::new();
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(":memory:", SystemClock).unwrap());
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let alice = nostr::prelude::Keys::generate().public_key();
        let bob = nostr::prelude::Keys::generate().public_key();

        let ordinary = pool.relay(url.clone());
        let alice_first = pool.relay_for(url.clone(), Some(alice));
        let alice_second = pool.relay_for(url.clone(), Some(alice));
        let bob_relay = pool.relay_for(url, Some(bob));

        assert!(alice_first.is_same(&alice_second));
        assert!(!ordinary.is_same(&alice_first));
        assert!(!alice_first.is_same(&bob_relay));
    }
}
