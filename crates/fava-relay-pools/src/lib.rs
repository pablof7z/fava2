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

    /// Returns the stable relay for one URL and optional required
    /// read-authentication account.
    ///
    /// Panics after shutdown.
    pub fn relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay {
        let mut state = self.state.lock().expect("relay pool poisoned");
        assert!(!state.stopped, "relay acquisition after pool shutdown");
        let key = (url.clone(), account);
        if let Some(relay) = state.relays.get(&key) {
            return relay.clone();
        }
        let relay = match account {
            Some(account) => (self.create)(url).requiring_account(account),
            None => (self.create)(url),
        };
        state.relays.insert(key, relay.clone());
        relay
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
    use fava_relay::{OutboundFrame, Relay};
    use nostr::prelude::{Filter, Kind, RelayUrl};

    use super::RelayPool;

    const BOUND: Duration = Duration::from_secs(2);

    #[tokio::test]
    async fn one_stable_relay_survives_connection_demand() {
        let (transport, mut control) = ChannelTransport::new();
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(":memory:", SystemClock).unwrap());
        let created = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let created_for_pool = Arc::clone(&created);
        let pool = RelayPool::new(move |url| {
            created_for_pool.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Relay::new(url, transport.clone(), events.clone())
        });
        let url = RelayUrl::parse("wss://relay.example").unwrap();

        let first = pool.relay(url.clone(), None);
        let document = first.nip11();
        let request = tokio::time::timeout(BOUND, control.documents.recv())
            .await
            .unwrap()
            .unwrap();
        request.complete(None);
        while document.snapshot().is_none() {
            tokio::task::yield_now().await;
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(50), control.connects.recv())
                .await
                .is_err()
        );
        let second = pool.relay(url.clone(), None);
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
        assert_eq!(created.load(std::sync::atomic::Ordering::SeqCst), 1);
        drop(second);
        assert!(document.snapshot().is_some());

        pool.shutdown().await;
        assert!(pool.is_shutdown());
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
                    pool.relay(url, None)
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(created.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn one_relays_final_demand_does_not_close_another() {
        let (transport, mut control) = ChannelTransport::new();
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(":memory:", SystemClock).unwrap());
        let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
        let first = pool.relay(RelayUrl::parse("wss://one.example").unwrap(), None);
        let second = pool.relay(RelayUrl::parse("wss://two.example").unwrap(), None);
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
        let created = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let created_for_pool = Arc::clone(&created);
        let pool = RelayPool::new(move |url| {
            created_for_pool.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Relay::new(url, transport.clone(), events.clone())
        });
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let alice = nostr::prelude::Keys::generate().public_key();
        let bob = nostr::prelude::Keys::generate().public_key();

        pool.relay(url.clone(), None);
        pool.relay(url.clone(), Some(alice));
        pool.relay(url.clone(), Some(alice));
        pool.relay(url, Some(bob));

        // One relay per (URL, account): ordinary, alice, bob.
        assert_eq!(created.load(std::sync::atomic::Ordering::SeqCst), 3);
    }
}
