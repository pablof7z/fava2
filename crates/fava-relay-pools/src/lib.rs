//! Receives the demand for relay connectivity: one [`Relay`] per URL, kept
//! connected while anything holds it and closed when nothing does.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_relay::{Relay, RelayContext, WeakRelay};
use nostr::prelude::RelayUrl;

/// The app's relays.
#[derive(Clone)]
pub struct RelayPool {
    context: RelayContext,
    relays: Arc<Mutex<BTreeMap<RelayUrl, WeakRelay>>>,
}

impl RelayPool {
    pub fn new(context: RelayContext) -> Self {
        Self {
            context,
            relays: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// The relay at `url`. Holding it, or anything made from it, keeps the
    /// relay connected; every handle for a URL shares one relay.
    pub fn relay(&self, url: RelayUrl) -> Relay {
        let mut relays = self.relays.lock().expect("relay pool poisoned");
        relays.retain(|_, relay| relay.upgrade().is_some());
        if let Some(relay) = relays.get(&url).and_then(WeakRelay::upgrade) {
            return relay;
        }
        let relay = Relay::connect(&self.context, url.clone());
        relays.insert(url, relay.downgrade());
        relay
    }

    /// Closes every relay. Awaiting the future proves their tasks finished.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        self.context.shutdown()
    }

    pub fn is_shutdown(&self) -> bool {
        self.context.is_shutdown()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use fava_event_model::SystemClock;
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::Events;
    use fava_relay::channel_transport::ChannelTransport;
    use fava_relay::{OutboundFrame, RelayContext};
    use nostr::prelude::{Filter, Kind, RelayUrl};

    use super::RelayPool;

    const BOUND: Duration = Duration::from_secs(2);

    #[tokio::test]
    async fn handles_for_one_url_share_one_relay_until_the_last_is_dropped() {
        let (transport, mut control) = ChannelTransport::new();
        let path = std::env::temp_dir().join(format!(
            "fava-relay-pools-{}-handles.db",
            std::process::id()
        ));
        let events =
            Events::new(SqliteEventStore::<SystemClock>::create(path, SystemClock).unwrap());
        let pool = RelayPool::new(RelayContext::new(transport, Arc::new(events)));
        let url = RelayUrl::parse("wss://relay.example").unwrap();

        let first = pool.relay(url.clone());
        let mut connection = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap()
            .succeed();
        let second = pool.relay(url.clone());
        let _req = second.req([Filter::new().kind(Kind::TextNote)]);
        let write = tokio::time::timeout(BOUND, connection.writes.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(write.frame, OutboundFrame::Req { .. }));
        write.complete();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
                .await
                .is_err(),
            "a second connection was opened for the same URL"
        );

        drop((first, second, _req));
        tokio::time::timeout(BOUND, &mut connection.closed)
            .await
            .expect("the relay stayed connected with no users")
            .ok();

        let _again = pool.relay(url);
        tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .expect("asking again did not connect")
            .unwrap();
    }
}
