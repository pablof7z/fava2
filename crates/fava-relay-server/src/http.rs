//! Single-port HTTP/1.1 + WebSocket upgrade server built on `hyper` and `tokio-tungstenite`.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, Version, header};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::{ServerState, session};

const NOSTR_JSON_MIME: &str = "application/nostr+json";

/// Handles one accepted TCP connection over HTTP/1.1, dispatching WebSocket upgrades, NIP-11
/// metadata requests, and CORS preflight on the same port.
pub(crate) async fn serve_connection(
    stream: TcpStream,
    peer_addr: SocketAddr,
    state: Arc<ServerState>,
) {
    let upgrade_slot: Arc<Mutex<Option<OnUpgrade>>> = Arc::new(Mutex::new(None));
    let service = service_fn({
        let state = Arc::clone(&state);
        let upgrade_slot = Arc::clone(&upgrade_slot);
        move |req: Request<Incoming>| {
            let state = Arc::clone(&state);
            let upgrade_slot = Arc::clone(&upgrade_slot);
            async move { Ok::<_, Infallible>(dispatch_request(req, &state, &upgrade_slot)) }
        }
    });

    let conn = http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    let mut conn = std::pin::pin!(conn);

    tokio::select! {
        biased;
        _ = state.shutdown.cancelled() => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
            return;
        }
        result = conn.as_mut() => {
            if result.is_err() {
                return;
            }
        }
    }

    let Some(on_upgrade) = upgrade_slot
        .lock()
        .expect("upgrade slot lock poisoned")
        .take()
    else {
        return;
    };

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
}

/// Dispatches one HTTP/1.1 request.
///
/// Precedence: WebSocket `Upgrade: websocket` is checked before NIP-11
/// `Accept: application/nostr+json`.
fn dispatch_request(
    mut req: Request<Incoming>,
    state: &ServerState,
    upgrade_slot: &Arc<Mutex<Option<OnUpgrade>>>,
) -> Response<Full<Bytes>> {
    // 1. WebSocket upgrade takes precedence over NIP-11 Accept headers.
    if header_has_token(req.headers(), header::UPGRADE, "websocket") {
        return handle_websocket_upgrade(&mut req, upgrade_slot);
    }

    // 2. CORS preflight for browser NIP-11 fetches.
    if req.method() == Method::OPTIONS {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS")
            .body(Full::new(Bytes::new()))
            .expect("valid OPTIONS response");
    }

    // 3. NIP-11 relay metadata document.
    if req.method() == Method::GET && accepts_nostr_json(req.headers()) {
        return match &state.info_json {
            Some(json) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, NOSTR_JSON_MIME)
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(Full::new(json.clone()))
                .expect("valid NIP-11 response"),
            None => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(Full::new(Bytes::new()))
                .expect("valid 404 response"),
        };
    }

    // 4. All other HTTP requests require WebSocket upgrade.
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

fn handle_websocket_upgrade(
    req: &mut Request<Incoming>,
    upgrade_slot: &Arc<Mutex<Option<OnUpgrade>>>,
) -> Response<Full<Bytes>> {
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
            .body(Full::new(Bytes::from_static(
                b"unsupported Sec-WebSocket-Version; expected 13\n",
            )))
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

    let accept_key = derive_accept_key(ws_key.as_bytes());
    let Ok(accept_header) = HeaderValue::from_str(&accept_key) else {
        return bad_request("invalid Sec-WebSocket-Key header");
    };

    let on_upgrade = hyper::upgrade::on(req);
    *upgrade_slot.lock().expect("upgrade slot lock poisoned") = Some(on_upgrade);

    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_ACCEPT, accept_header)
        .body(Full::new(Bytes::new()))
        .expect("valid 101 response")
}

fn bad_request(message: &'static str) -> Response<Full<Bytes>> {
    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .body(Full::new(Bytes::from_static(message.as_bytes())))
        .expect("valid 400 response")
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
