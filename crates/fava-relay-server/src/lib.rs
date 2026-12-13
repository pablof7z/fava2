//! Thin, composable Nostr relay server over `fava-event-store`.
#![doc = include_str!("../README.md")]

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use bytes::Bytes;
use fava_event_store::EventCache;
use fava_primitives::RelayUrl;
use tokio::net::{TcpListener, ToSocketAddrs};
use tokio::sync::{Mutex, RwLock, mpsc};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

mod auth;
mod http;
mod hub;
mod info;
mod policy;
mod session;

pub use auth::{AuthConfig, DEFAULT_AUTH_FRESHNESS_WINDOW};
pub use info::RelayInfo;
pub use policy::{
    ConnectionContext, ConnectionId, ReadDecision, RelayPolicy, WriteDecision, WriteEffects,
};

use hub::SubscriptionHub;
use policy::AllowAllPolicy;

/// Default bounded outbound message queue capacity per peer connection.
pub const DEFAULT_PEER_QUEUE_CAPACITY: usize = 256;

/// Default maximum WebSocket message size accepted per frame (512 KiB).
pub const DEFAULT_MAX_MESSAGE_SIZE: usize = 512 * 1024;

pub(crate) struct ServerState {
    pub(crate) store: Arc<dyn EventCache>,
    pub(crate) admission: Arc<Mutex<()>>,
    pub(crate) policy: Arc<dyn RelayPolicy>,
    pub(crate) info_json: Option<Bytes>,
    pub(crate) auth: Option<AuthConfig>,
    pub(crate) bound_url: RelayUrl,
    pub(crate) hub: Arc<RwLock<SubscriptionHub>>,
    pub(crate) peer_queue_capacity: usize,
    pub(crate) max_message_size: usize,
    pub(crate) shutdown: CancellationToken,
    pub(crate) next_conn_id: AtomicU64,
}

/// Builder for configuring a [`RelayServer`].
pub struct RelayServerBuilder {
    store: Arc<dyn EventCache>,
    policy: Arc<dyn RelayPolicy>,
    info: Option<RelayInfo>,
    auth: Option<AuthConfig>,
    peer_queue_capacity: usize,
    max_message_size: usize,
}

impl RelayServerBuilder {
    /// Installs a caller-supplied [`RelayPolicy`] for write admission, `REQ` gating, and per-event
    /// read visibility. Defaults to an allow-all policy.
    #[must_use]
    pub fn policy(mut self, policy: impl RelayPolicy) -> Self {
        self.policy = Arc::new(policy);
        self
    }

    /// Configures the NIP-11 relay information document served to HTTP `Accept: application/nostr+json`
    /// requests on the same port.
    #[must_use]
    pub fn info(mut self, info: RelayInfo) -> Self {
        self.info = Some(info);
        self
    }

    /// Enables server-side NIP-42 authentication challenges on every new WebSocket connection.
    #[must_use]
    pub fn auth(mut self, config: AuthConfig) -> Self {
        self.auth = Some(config);
        self
    }

    /// Sets the bounded outbound message queue capacity per peer connection for slow-peer
    /// isolation (default: 256; clamped to at least 1).
    #[must_use]
    pub fn peer_queue_capacity(mut self, capacity: usize) -> Self {
        self.peer_queue_capacity = capacity.max(1);
        self
    }

    /// Sets the maximum WebSocket message size passed to `tokio-tungstenite` (default: 512 KiB).
    #[must_use]
    pub fn max_message_size(mut self, bytes: usize) -> Self {
        self.max_message_size = bytes.max(1);
        self
    }

    /// Finalizes configuration into a [`RelayServer`] ready to bind or serve.
    #[must_use]
    pub fn build(self) -> RelayServer {
        let auth_enabled = self.auth.is_some();
        let extra_nips = self.policy.supported_nips();
        let info = self
            .info
            .map(|info| info.finalize(auth_enabled, extra_nips));
        RelayServer {
            store: self.store,
            policy: self.policy,
            info,
            auth: self.auth,
            peer_queue_capacity: self.peer_queue_capacity,
            max_message_size: self.max_message_size,
        }
    }
}

/// Configured Nostr relay server ready to bind to an address or serve an existing listener.
pub struct RelayServer {
    store: Arc<dyn EventCache>,
    policy: Arc<dyn RelayPolicy>,
    info: Option<RelayInfo>,
    auth: Option<AuthConfig>,
    peer_queue_capacity: usize,
    max_message_size: usize,
}

impl RelayServer {
    /// Starts building a relay over any `fava-event-store` [`EventCache`] (for example
    /// `EventStore::new(SqliteStoreBackend::open(...)?)`,
    /// `EventStore::new(MemoryStoreBackend::unbounded())`, or a custom `StoreBackend`).
    pub fn builder(store: Arc<dyn EventCache>) -> RelayServerBuilder {
        RelayServerBuilder {
            store,
            policy: Arc::new(AllowAllPolicy),
            info: None,
            auth: None,
            peer_queue_capacity: DEFAULT_PEER_QUEUE_CAPACITY,
            max_message_size: DEFAULT_MAX_MESSAGE_SIZE,
        }
    }

    /// Binds to `addr` (supports `127.0.0.1:0` for ephemeral test ports) and starts serving.
    pub async fn bind(self, addr: impl ToSocketAddrs) -> io::Result<RelayHandle> {
        let listener = TcpListener::bind(addr).await?;
        self.serve(listener)
    }

    /// Serves over an already-bound [`TcpListener`]. Must be called inside a Tokio runtime.
    pub fn serve(self, listener: TcpListener) -> io::Result<RelayHandle> {
        let local_addr = listener.local_addr()?;
        let url = RelayUrl::parse(&format!("ws://{local_addr}"))
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err.to_string()))?;

        let info_json = match self.info {
            Some(info) => {
                let serialized = serde_json::to_vec(&info)
                    .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
                Some(Bytes::from(serialized))
            }
            None => None,
        };

        let state = Arc::new(ServerState {
            store: self.store,
            admission: Arc::new(Mutex::new(())),
            policy: self.policy,
            info_json,
            auth: self.auth,
            bound_url: url.clone(),
            hub: Arc::new(RwLock::new(SubscriptionHub::new())),
            peer_queue_capacity: self.peer_queue_capacity,
            max_message_size: self.max_message_size,
            shutdown: CancellationToken::new(),
            next_conn_id: AtomicU64::new(1),
        });

        let (active_tx, active_rx) = mpsc::channel::<()>(1);
        let accept_state = Arc::clone(&state);
        let accept_handle = tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    biased;
                    _ = accept_state.shutdown.cancelled() => break,
                    res = listener.accept() => res,
                };
                let (stream, peer_addr) = match accepted {
                    Ok(pair) => pair,
                    Err(_) => continue,
                };
                let conn_state = Arc::clone(&accept_state);
                let conn_guard = active_tx.clone();
                tokio::spawn(async move {
                    let _guard = conn_guard;
                    http::serve_connection(stream, peer_addr, conn_state).await;
                });
            }
            drop(active_tx);
        });

        Ok(RelayHandle {
            local_addr,
            url,
            state,
            accept_handle: Some(accept_handle),
            active_rx,
        })
    }
}

/// Handle to a running [`RelayServer`] exposing its bound address, URL, and graceful shutdown.
pub struct RelayHandle {
    local_addr: SocketAddr,
    url: RelayUrl,
    state: Arc<ServerState>,
    accept_handle: Option<JoinHandle<()>>,
    active_rx: mpsc::Receiver<()>,
}

impl RelayHandle {
    /// Local TCP address the relay listener is bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Canonical `ws://` [`RelayUrl`] for the bound local address.
    pub fn url(&self) -> RelayUrl {
        self.url.clone()
    }

    /// Stops accepting new connections, closes active peer sessions, waits for all connection
    /// tasks to exit, and calls [`EventCache::flush`] so queued background writes finish cleanly.
    pub async fn shutdown(mut self) {
        self.state.shutdown.cancel();
        if let Some(handle) = self.accept_handle.take() {
            let _ = handle.await;
        }
        while self.active_rx.recv().await.is_some() {}
        let store = Arc::clone(&self.state.store);
        let _ = tokio::task::spawn_blocking(move || store.flush()).await;
    }
}

impl Drop for RelayHandle {
    fn drop(&mut self) {
        self.state.shutdown.cancel();
    }
}
