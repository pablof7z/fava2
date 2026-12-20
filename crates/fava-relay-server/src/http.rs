//! Single-port HTTP/1.1 + WebSocket upgrade server and embeddable endpoint over `hyper` and
//! `tokio-tungstenite`.

use std::convert::Infallible;
use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use fava_primitives::RelayUrl;
use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, Version, header};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_util::sync::CancellationToken;

use crate::{ServerState, session};

const NOSTR_JSON_MIME: &str = "application/nostr+json";

pub(crate) struct SessionTracker {
    active_tx: Mutex<Option<mpsc::Sender<()>>>,
    active_rx: tokio::sync::Mutex<mpsc::Receiver<()>>,
}

impl SessionTracker {
    pub(crate) fn new() -> Self {
        let (active_tx, active_rx) = mpsc::channel::<()>(1);
        Self {
            active_tx: Mutex::new(Some(active_tx)),
            active_rx: tokio::sync::Mutex::new(active_rx),
        }
    }

    fn acquire_guard(&self, shutdown: &CancellationToken) -> Option<mpsc::Sender<()>> {
        let tx = self.active_tx.lock().expect("active_tx lock poisoned");
        if shutdown.is_cancelled() {
            return None;
        }
        tx.clone()
    }

    async fn shutdown(&self, shutdown: &CancellationToken) {
        shutdown.cancel();
        let baseline = self
            .active_tx
            .lock()
            .expect("active_tx lock poisoned")
            .take();
        drop(baseline);
        let mut rx = self.active_rx.lock().await;
        while rx.recv().await.is_some() {}
    }
}

/// Embeddable Nostr WebSocket and NIP-11 HTTP endpoint backed by a configured [`crate::RelayServer`].
///
/// Cheaply [`Clone`], `Send + Sync + 'static`. Call [`RelayEndpoint::handle_http`] from any
/// `hyper` or `axum` service to serve Nostr WebSocket upgrades and NIP-11 metadata on a shared
/// listener alongside custom HTTP routes.
#[derive(Clone)]
pub struct RelayEndpoint {
    pub(crate) state: Arc<ServerState>,
    pub(crate) tracker: Arc<SessionTracker>,
}

impl fmt::Debug for RelayEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RelayEndpoint")
            .field("url", &self.state.bound_url)
            .finish_non_exhaustive()
    }
}

impl RelayEndpoint {
    /// Canonical `ws://` or `wss://` [`RelayUrl`] configured for this endpoint.
    pub fn url(&self) -> &RelayUrl {
        &self.state.bound_url
    }

    /// Dispatches a Nostr WebSocket upgrade or NIP-11 metadata request if applicable.
    ///
    /// - When `Upgrade: websocket` is present, validates the handshake headers, registers a
    ///   connection upgrade via `hyper::upgrade::on(req)`, spawns the session task, and returns
    ///   `Some(101 Switching Protocols)` (or `Some(400 Bad Request)` / `Some(503 Service Unavailable)`).
    /// - When the request is `GET` with `Accept: application/nostr+json` and NIP-11 metadata was
    ///   configured via [`crate::RelayServerBuilder::info`], returns `Some(200 OK)` with JSON and
    ///   CORS headers.
    /// - Returns `None` for all other requests without consuming `req`, leaving routing, CORS
    ///   preflight, and body streaming to the outer HTTP server.
    pub fn handle_http<B>(
        &self,
        req: &mut Request<B>,
        peer_addr: SocketAddr,
    ) -> Option<Response<Bytes>> {
        // 1. WebSocket upgrade takes precedence over NIP-11 Accept headers.
        if header_has_token(req.headers(), header::UPGRADE, "websocket") {
            return Some(self.handle_websocket_upgrade(req, peer_addr));
        }

        // 2. NIP-11 relay metadata document when configured.
        if req.method() == Method::GET
            && accepts_nostr_json(req.headers())
            && let Some(json) = &self.state.info_json
        {
            return Some(
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, NOSTR_JSON_MIME)
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "*")
                    .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS")
                    .body(json.clone())
                    .expect("valid NIP-11 response"),
            );
        }

        None
    }

    /// Signals shutdown to all active WebSocket sessions, waits for session tasks to drain, and
    /// calls `EventCache::flush` so queued background writes finish cleanly.
    ///
    /// Idempotent when called multiple times.
    pub async fn shutdown(&self) {
        self.tracker.shutdown(&self.state.shutdown).await;
        let store = Arc::clone(&self.state.store);
        let _ = tokio::task::spawn_blocking(move || store.flush()).await;
    }

    fn handle_websocket_upgrade<B>(
        &self,
        req: &mut Request<B>,
        peer_addr: SocketAddr,
    ) -> Response<Bytes> {
        if req.method() != Method::GET || req.version() < Version::HTTP_11 {
            return bad_request("WebSocket upgrade requires HTTP/1.1 GET");
        }
        if !header_has_token(req.headers(), header::CONNECTION, "upgrade") {
            return bad_request("missing Connection: upgrade header");
        }
        let version = req
            .headers()
            .get(header::SEC_WEBSOCKET_VERSION)
            .and_then(|value| value.to_str().ok())
            .map(str::trim);
        if version != Some("13") {
            return Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .header(header::SEC_WEBSOCKET_VERSION, "13")
                .body(Bytes::from_static(
                    b"unsupported Sec-WebSocket-Version; expected 13\n",
                ))
                .expect("valid 400 response");
        }
        let Some(ws_key) = req
            .headers()
            .get(header::SEC_WEBSOCKET_KEY)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|key| !key.is_empty())
        else {
            return bad_request("missing Sec-WebSocket-Key header");
        };
        if !is_valid_websocket_key(ws_key) {
            return bad_request("invalid Sec-WebSocket-Key header");
        }

        let accept_key = derive_accept_key(ws_key.as_bytes());
        let accept_header =
            HeaderValue::from_str(&accept_key).expect("derive_accept_key returns ASCII base64");

        let Some(guard) = self.tracker.acquire_guard(&self.state.shutdown) else {
            return Response::builder()
                .status(StatusCode::SERVICE_UNAVAILABLE)
                .header(header::CONNECTION, "close")
                .body(Bytes::from_static(b"relay is shutting down\n"))
                .expect("valid 503 response");
        };

        let on_upgrade = hyper::upgrade::on(req);
        let state = Arc::clone(&self.state);
        tokio::spawn(async move {
            let _guard = guard;
            let upgraded = tokio::select! {
                biased;
                _ = state.shutdown.cancelled() => return,
                result = on_upgrade => match result {
                    Ok(upgraded) => upgraded,
                    Err(_) => return,
                },
            };

            let mut ws_config = WebSocketConfig::default();
            ws_config.max_message_size = Some(state.max_message_size);
            ws_config.max_frame_size = Some(state.max_message_size);

            let ws = WebSocketStream::from_raw_socket(
                TokioIo::new(upgraded),
                Role::Server,
                Some(ws_config),
            )
            .await;
            session::run_session(ws, peer_addr, state).await;
        });

        Response::builder()
            .status(StatusCode::SWITCHING_PROTOCOLS)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_ACCEPT, accept_header)
            .body(Bytes::new())
            .expect("valid 101 response")
    }
}

/// Handles one accepted TCP connection over HTTP/1.1 using [`RelayEndpoint`] plus standalone
/// `OPTIONS` CORS preflight, NIP-11 `404` fallback, and `426 Upgrade Required`.
pub(crate) async fn serve_connection(
    stream: TcpStream,
    peer_addr: SocketAddr,
    endpoint: &RelayEndpoint,
) {
    let service = service_fn({
        let endpoint = endpoint.clone();
        move |req: Request<Incoming>| {
            let endpoint = endpoint.clone();
            async move { Ok::<_, Infallible>(dispatch_standalone(req, peer_addr, &endpoint)) }
        }
    });

    let conn = http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    let mut conn = std::pin::pin!(conn);

    tokio::select! {
        biased;
        _ = endpoint.state.shutdown.cancelled() => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
        _ = conn.as_mut() => {}
    }
}

fn dispatch_standalone(
    mut req: Request<Incoming>,
    peer_addr: SocketAddr,
    endpoint: &RelayEndpoint,
) -> Response<Full<Bytes>> {
    if let Some(response) = endpoint.handle_http(&mut req, peer_addr) {
        return response.map(Full::new);
    }

    // Standalone CORS preflight for browser NIP-11 fetches.
    if req.method() == Method::OPTIONS {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS")
            .body(Full::new(Bytes::new()))
            .expect("valid OPTIONS response");
    }

    // Standalone NIP-11 returns 404 when metadata is not configured.
    if req.method() == Method::GET && accepts_nostr_json(req.headers()) {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Full::new(Bytes::new()))
            .expect("valid 404 response");
    }

    // All other HTTP requests require WebSocket upgrade.
    Response::builder()
        .status(StatusCode::UPGRADE_REQUIRED)
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "Upgrade")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Full::new(Bytes::from_static(
            b"Please use a Nostr client to connect.\n",
        )))
        .expect("valid 426 response")
}

fn bad_request(message: &'static str) -> Response<Bytes> {
    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .body(Bytes::from_static(message.as_bytes()))
        .expect("valid 400 response")
}

/// Validates RFC 6455 `Sec-WebSocket-Key`: standard base64 of 16 bytes (24 ASCII chars,
/// 22nd char with 4 zero padding bits, ending in `==`).
fn is_valid_websocket_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    bytes.len() == 24
        && bytes[..22]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')
        && matches!(bytes[21], b'A' | b'Q' | b'g' | b'w')
        && bytes[22] == b'='
        && bytes[23] == b'='
}

fn header_has_token(headers: &HeaderMap, name: header::HeaderName, expected: &str) -> bool {
    headers
        .get_all(name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|token| token.trim().eq_ignore_ascii_case(expected))
}

fn accepts_nostr_json(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|entry| entry.split(';').next().unwrap_or("").trim())
        .any(|media_type| media_type.eq_ignore_ascii_case(NOSTR_JSON_MIME))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fava_event_builder::EventBuilder;
    use fava_event_model::{CoordinateState, DeletionTarget, EventChange, EventWithRelays};
    use fava_event_store::{EventCache, EventStore, StoreBackend};
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_primitives::{
        ClientMessage, Coordinate, Event, EventId, FilterSnapshot, KIND_AUTH, KIND_TEXT_NOTE,
        PublicKey, RelayMessage, RelayUrl, Tag, Timestamp, decode_relay_message,
        encode_client_message,
    };
    use fava_test_support::TestAccount;
    use futures_util::{SinkExt, StreamExt};
    use http_body_util::BodyExt;
    use tokio::net::TcpListener;
    use tokio_tungstenite::connect_async;
    use tokio_tungstenite::tungstenite::Message;

    use super::*;
    use crate::{AuthConfig, RelayInfo, RelayServer};

    #[derive(Clone)]
    struct DelayedWriteBackend {
        inner: MemoryStoreBackend,
        delay: Duration,
    }

    impl StoreBackend for DelayedWriteBackend {
        type Error = std::convert::Infallible;

        fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
            std::thread::sleep(self.delay);
            self.inner.write(changes)
        }

        fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
            self.inner.stop(stopped, unmark)
        }

        fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
            self.inner.read(filters)
        }

        fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
            self.inner.latest(coordinate)
        }

        fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
            self.inner.is_deleted(id, author)
        }

        fn count(&self) -> Result<u64, Self::Error> {
            self.inner.count()
        }
    }

    #[tokio::test]
    async fn embedded_hyper_multiroute_server_and_idempotent_shutdown() {
        let physical = MemoryStoreBackend::unbounded();
        let delayed = DelayedWriteBackend {
            inner: physical.clone(),
            delay: Duration::from_millis(90),
        };
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(delayed));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let bound_url = RelayUrl::parse(&format!("ws://{addr}")).unwrap();

        let endpoint = RelayServer::builder(Arc::clone(&store))
            .info(RelayInfo {
                name: Some("Embedded Multi-Route".into()),
                supported_nips: Vec::new(),
                ..Default::default()
            })
            .auth(AuthConfig::default())
            .build()
            .into_endpoint(bound_url.clone());

        assert_eq!(endpoint.url(), &bound_url);

        let outer_shutdown = CancellationToken::new();
        let accept_shutdown = outer_shutdown.clone();
        let accept_endpoint = endpoint.clone();
        let accept_task = tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    biased;
                    _ = accept_shutdown.cancelled() => break,
                    res = listener.accept() => res,
                };
                let Ok((stream, peer_addr)) = accepted else {
                    continue;
                };
                let ep = accept_endpoint.clone();
                let conn_shutdown = accept_shutdown.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |mut req: Request<Incoming>| {
                        let ep = ep.clone();
                        async move {
                            if let Some(resp) = ep.handle_http(&mut req, peer_addr) {
                                return Ok::<_, Infallible>(resp.map(Full::new));
                            }

                            match (req.method().clone(), req.uri().path()) {
                                (Method::OPTIONS, "/upload") => Ok(Response::builder()
                                    .status(StatusCode::NO_CONTENT)
                                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                                    .header(
                                        header::ACCESS_CONTROL_ALLOW_METHODS,
                                        "PUT, DELETE, OPTIONS",
                                    )
                                    .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Authorization")
                                    .body(Full::new(Bytes::new()))
                                    .unwrap()),
                                (Method::PUT, "/upload") => {
                                    let mut total = 0_usize;
                                    let mut body = req.into_body();
                                    while let Some(frame) = body.frame().await {
                                        if let Ok(frame) = frame
                                            && let Some(chunk) = frame.data_ref()
                                        {
                                            total += chunk.len();
                                        }
                                    }
                                    Ok(Response::builder()
                                        .status(StatusCode::CREATED)
                                        .body(Full::new(Bytes::from(format!("uploaded:{total}"))))
                                        .unwrap())
                                }
                                (Method::GET, "/healthz") => Ok(Response::builder()
                                    .status(StatusCode::OK)
                                    .body(Full::new(Bytes::from_static(b"ok")))
                                    .unwrap()),
                                _ => Ok(Response::builder()
                                    .status(StatusCode::NOT_FOUND)
                                    .body(Full::new(Bytes::from_static(b"not found")))
                                    .unwrap()),
                            }
                        }
                    });

                    let conn = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .with_upgrades();
                    let mut conn = std::pin::pin!(conn);
                    tokio::select! {
                        biased;
                        _ = conn_shutdown.cancelled() => {
                            conn.as_mut().graceful_shutdown();
                            let _ = conn.await;
                        }
                        _ = conn.as_mut() => {}
                    }
                });
            }
        });

        let http_base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // 1. GET /healthz handled by outer router.
        let health = client
            .get(format!("{http_base}/healthz"))
            .send()
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        assert_eq!(health.text().await.unwrap(), "ok");

        // 2. OPTIONS /upload handled by outer router (Allow-Methods + Authorization).
        let preflight = client
            .request(Method::OPTIONS, format!("{http_base}/upload"))
            .send()
            .await
            .unwrap();
        assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            preflight
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_METHODS)
                .unwrap()
                .to_str()
                .unwrap(),
            "PUT, DELETE, OPTIONS"
        );
        assert_eq!(
            preflight
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
                .unwrap()
                .to_str()
                .unwrap(),
            "Authorization"
        );

        // 3. PUT /upload streaming body arrives unconsumed by RelayEndpoint::handle_http.
        let payload = vec![b'a'; 128 * 1024];
        let upload = client
            .put(format!("{http_base}/upload"))
            .body(payload.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(upload.status(), StatusCode::CREATED);
        assert_eq!(
            upload.text().await.unwrap(),
            format!("uploaded:{}", payload.len())
        );

        // 4. NIP-11 GET / served by RelayEndpoint with CORS headers and NIP-42.
        let nip11 = client
            .get(format!("{http_base}/"))
            .header(header::ACCEPT, NOSTR_JSON_MIME)
            .send()
            .await
            .unwrap();
        assert_eq!(nip11.status(), StatusCode::OK);
        assert_eq!(
            nip11
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .unwrap()
                .to_str()
                .unwrap(),
            "*"
        );
        let doc_text = nip11.text().await.unwrap();
        let doc: serde_json::Value = serde_json::from_str(&doc_text).unwrap();
        assert_eq!(doc["name"], "Embedded Multi-Route");
        assert_eq!(doc["supported_nips"], serde_json::json!([1, 9, 11, 40, 42]));

        // 5. Nostr WS on the same port: AUTH challenge -> AUTH -> EVENT -> keep session open.
        let (mut ws, _) = connect_async(endpoint.url().as_str()).await.unwrap();
        let challenge = loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected AUTH challenge");
            };
            if let Some(RelayMessage::Auth { challenge }) =
                decode_relay_message(txt.as_str()).unwrap()
            {
                break challenge;
            }
        };

        let alice = TestAccount::new("alice");
        let auth_ev = alice
            .sign(
                EventBuilder::new()
                    .kind(KIND_AUTH)
                    .add_tags([
                        Tag::custom("challenge", [challenge]),
                        Tag::custom("relay", [bound_url.as_str()]),
                    ])
                    .created_at(Timestamp::now())
                    .finalize(alice.public_key())
                    .unwrap(),
            )
            .await;
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Auth(auth_ev.clone()))
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected AUTH OK");
            };
            if matches!(
                decode_relay_message(txt.as_str()).unwrap(),
                Some(RelayMessage::Ok { event_id, accepted: true, .. }) if event_id == auth_ev.id
            ) {
                break;
            }
        }

        let note = alice
            .sign(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("embedded-note")
                    .created_at(Timestamp::from_secs(1_700_000_000))
                    .finalize(alice.public_key())
                    .unwrap(),
            )
            .await;
        ws.send(Message::Text(
            encode_client_message(&ClientMessage::Event(note.clone()))
                .unwrap()
                .into(),
        ))
        .await
        .unwrap();
        loop {
            let Some(Ok(Message::Text(txt))) = ws.next().await else {
                panic!("expected note OK");
            };
            if matches!(
                decode_relay_message(txt.as_str()).unwrap(),
                Some(RelayMessage::Ok { event_id, accepted: true, .. }) if event_id == note.id
            ) {
                break;
            }
        }

        // 6. endpoint.shutdown() drains active WS sessions and flushes delayed store writes.
        endpoint.shutdown().await;

        let closed = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match ws.next().await {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return true,
                    Some(Ok(_)) => continue,
                }
            }
        })
        .await
        .expect("active WS session must close during endpoint.shutdown");
        assert!(closed);

        // Immediately after endpoint.shutdown() returns, delayed write has been flushed to backend.
        let persisted = physical.read(&[FilterSnapshot::new().id(note.id)]).unwrap();
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].id(), note.id);

        // 7. Second shutdown() call is idempotent, and WS upgrades after shutdown return 503.
        endpoint.shutdown().await;
        let mut fake_ws_req = Request::builder()
            .method(Method::GET)
            .uri("/")
            .version(Version::HTTP_11)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_VERSION, "13")
            .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
            .body(())
            .unwrap();
        let after_shutdown = endpoint.handle_http(&mut fake_ws_req, addr).unwrap();
        assert_eq!(after_shutdown.status(), StatusCode::SERVICE_UNAVAILABLE);

        outer_shutdown.cancel();
        let _ = accept_task.await;
    }

    #[test]
    fn handle_http_returns_none_for_unconfigured_nip11_and_non_relay_requests() {
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
        let bound_url = RelayUrl::parse("ws://127.0.0.1:8080").unwrap();
        let endpoint = RelayServer::builder(store).build().into_endpoint(bound_url);
        let peer: SocketAddr = "127.0.0.1:12345".parse().unwrap();

        let mut nip11_req = Request::builder()
            .method(Method::GET)
            .uri("/")
            .header(header::ACCEPT, NOSTR_JSON_MIME)
            .body(())
            .unwrap();
        assert!(endpoint.handle_http(&mut nip11_req, peer).is_none());

        let mut options_req = Request::builder()
            .method(Method::OPTIONS)
            .uri("/upload")
            .body(())
            .unwrap();
        assert!(endpoint.handle_http(&mut options_req, peer).is_none());

        let mut put_req = Request::builder()
            .method(Method::PUT)
            .uri("/upload")
            .body(())
            .unwrap();
        assert!(endpoint.handle_http(&mut put_req, peer).is_none());

        let mut browser_get = Request::builder()
            .method(Method::GET)
            .uri("/")
            .header(header::ACCEPT, "text/html")
            .body(())
            .unwrap();
        assert!(endpoint.handle_http(&mut browser_get, peer).is_none());
    }

    #[test]
    fn websocket_upgrade_rejects_malformed_sec_websocket_key() {
        let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
        let bound_url = RelayUrl::parse("ws://127.0.0.1:8080").unwrap();
        let endpoint = RelayServer::builder(store).build().into_endpoint(bound_url);
        let peer: SocketAddr = "127.0.0.1:12345".parse().unwrap();

        let make_ws_req = |key: &str| {
            Request::builder()
                .method(Method::GET)
                .uri("/")
                .version(Version::HTTP_11)
                .header(header::CONNECTION, "Upgrade")
                .header(header::UPGRADE, "websocket")
                .header(header::SEC_WEBSOCKET_VERSION, "13")
                .header(header::SEC_WEBSOCKET_KEY, key)
                .body(())
                .unwrap()
        };

        for bad_key in [
            "not-base64",
            "dGhlIHNhbXBsZSBub25jZQ=",
            "dGhlIHNhbXBsZSBub25jZQ==extra",
            "dGhlIHNhbXBsZSBub25jZQ=a",
            "dGhlIHNhbXBsZSBub25jZR==", // 22nd char 'R' has non-zero lower 4 bits
            "dGhlIHNhbXBsZSBub25j-Q==", // URL-safe '-' not standard base64
            "   ",
        ] {
            let mut req = make_ws_req(bad_key);
            let resp = endpoint
                .handle_http(&mut req, peer)
                .expect("websocket upgrade should return 400");
            assert_eq!(
                resp.status(),
                StatusCode::BAD_REQUEST,
                "expected 400 for key {bad_key:?}"
            );
        }

        for good_key in [
            "dGhlIHNhbXBsZSBub25jZQ==",
            "AAAAAAAAAAAAAAAAAAAAAA==",
            "AAAAAAAAAAAAAAAAAAAAAg==",
            "AAAAAAAAAAAAAAAAAAAAAw==",
        ] {
            assert!(
                is_valid_websocket_key(good_key),
                "expected valid key {good_key:?}"
            );
        }
    }
}
