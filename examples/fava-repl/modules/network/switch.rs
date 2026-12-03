//! The wrapper around a `Transport` that can be taken offline.

use std::sync::{Arc, Mutex, Weak};

use fava_live::{Live, Value as LiveValue};
use fava_primitives::RelayUrl;
use fava_relay::{
    BoxFuture, ClientMessage, TrafficCallback, Transport, TransportConnection, TransportError,
    TransportSession,
};
use serde_json::Value as JsonValue;

const OFFLINE: &str = "offline";

struct Shared {
    inner: Arc<dyn Transport>,
    online: LiveValue<bool>,
    open: Mutex<Vec<Weak<Tracked>>>,
}

/// A `Transport` that delegates to another until [`offline`](Self::offline), then fails every
/// connect and NIP-11 fetch with "offline" and closes the connections it had opened.
#[derive(Clone)]
pub(super) struct Switch(Arc<Shared>);

impl Switch {
    pub(super) fn new(inner: Arc<dyn Transport>) -> Self {
        Self(Arc::new(Shared {
            inner,
            online: LiveValue::new(true),
            open: Mutex::new(Vec::new()),
        }))
    }

    pub(super) fn online_live(&self) -> Live<bool> {
        self.0.online.live()
    }

    pub(super) fn is_online(&self) -> bool {
        *self.0.online.snapshot()
    }

    /// Closes every open connection; every new connect fails until [`online`](Self::online).
    pub(super) fn offline(&self) {
        // The flag first: a connect that finishes after this sees it and closes its own session.
        let _ = self.0.online.set(false);
        let open = std::mem::take(&mut *lock(&self.0.open));
        for connection in open.iter().filter_map(Weak::upgrade) {
            connection.close();
        }
    }

    pub(super) fn online(&self) {
        let _ = self.0.online.set(true);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Transport for Switch {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let shared = Arc::clone(&self.0);
        Box::pin(async move {
            if !*shared.online.snapshot() {
                return Err(TransportError::new(OFFLINE));
            }
            let session = shared.inner.connect(relay).await?;
            let tracked = Arc::new(Tracked(session.connection));
            {
                let mut open = lock(&shared.open);
                open.retain(|connection| connection.strong_count() > 0);
                open.push(Arc::downgrade(&tracked));
            }
            if !*shared.online.snapshot() {
                tracked.close();
                return Err(TransportError::new(OFFLINE));
            }
            Ok(TransportSession {
                connection: tracked,
                incoming: session.incoming,
            })
        })
    }

    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
        let shared = Arc::clone(&self.0);
        Box::pin(async move {
            if !*shared.online.snapshot() {
                return Err(TransportError::new(OFFLINE));
            }
            shared.inner.document(relay).await
        })
    }
}

/// One connection the switch opened, so `offline` can reach it.
struct Tracked(Arc<dyn TransportConnection>);

impl TransportConnection for Tracked {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        self.0.write(message)
    }

    fn close(&self) {
        self.0.close();
    }

    fn on_traffic(
        &self,
        callback: Option<TrafficCallback>,
    ) -> BoxFuture<Result<(), TransportError>> {
        self.0.on_traffic(callback)
    }

    fn check_liveness(&self) {
        self.0.check_liveness();
    }
}
