use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_primitives::{FilterSnapshot, RelayUrl};
use fava_relay::{
    ClientMessage, RelayMessage, Traffic, TrafficCallback, Transport, TransportError,
    TransportSession,
};
use fava_transport_websocket::WebSocketTransport;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value as JsonValue, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

const STEP_TIMEOUT: Duration = Duration::from_secs(5);

enum ServerCommand {
    SendText(String),
    SendClose(String),
}

struct MockWsServer {
    commands: mpsc::UnboundedSender<ServerCommand>,
    received_frames: mpsc::UnboundedReceiver<String>,
    received_pings: mpsc::UnboundedReceiver<()>,
    peer_closed: Option<oneshot::Receiver<()>>,
    accepted_connections: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Drop for MockWsServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct MockHttpServer {
    url: RelayUrl,
    request: Option<oneshot::Receiver<String>>,
    recorded_request: Option<String>,
    task: JoinHandle<()>,
}

impl Drop for MockHttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedTraffic {
    relay: RelayUrl,
    kind: String,
    text: String,
}

#[derive(Default, World)]
struct W {
    transport: WebSocketTransport,
    relay_url: Option<RelayUrl>,
    ws_server: Option<MockWsServer>,
    http_server: Option<MockHttpServer>,
    session: Option<TransportSession>,
    connect_error: Option<TransportError>,
    traffic: Arc<Mutex<Vec<RecordedTraffic>>>,
    document_result: Option<Result<Option<JsonValue>, TransportError>>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("relay_url", &self.relay_url)
            .field("has_session", &self.session.is_some())
            .field("connect_error", &self.connect_error)
            .field("document_result", &self.document_result)
            .finish()
    }
}

fn unquote_cell(cell: &str) -> String {
    cell.strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap_or(cell)
        .to_owned()
}

fn make_traffic_callback(records: &Arc<Mutex<Vec<RecordedTraffic>>>) -> TrafficCallback {
    let records = Arc::clone(records);
    Arc::new(move |relay, event| {
        let (kind, text) = match event {
            Traffic::Sending(raw) => ("send", raw.to_owned()),
            Traffic::Sent => ("sent", String::new()),
            Traffic::SendFailed(err) => ("failed", err.to_string()),
            Traffic::Received(raw) => ("read", raw.to_owned()),
        };
        records.lock().unwrap().push(RecordedTraffic {
            relay: relay.clone(),
            kind: kind.to_owned(),
            text,
        });
    })
}

async fn recv_incoming(session: &mut TransportSession) -> Result<RelayMessage, TransportError> {
    timeout(STEP_TIMEOUT, session.incoming.recv())
        .await
        .expect("timed out waiting for incoming relay message")
        .expect("incoming channel closed unexpectedly")
}

#[given("a loopback WebSocket relay server on 127.0.0.1")]
async fn given_ws_server(w: &mut W) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let url: RelayUrl = format!("ws://{address}").parse().unwrap();

    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<ServerCommand>();
    let (frame_tx, frame_rx) = mpsc::unbounded_channel::<String>();
    let (ping_tx, ping_rx) = mpsc::unbounded_channel::<()>();
    let (closed_tx, closed_rx) = oneshot::channel::<()>();
    let accepted_connections = Arc::new(AtomicUsize::new(0));
    let accepted = Arc::clone(&accepted_connections);

    let task = tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        accepted.fetch_add(1, Ordering::SeqCst);
        let Ok(mut socket) = accept_async(stream).await else {
            return;
        };
        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => match cmd {
                    Some(ServerCommand::SendText(text)) => {
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(ServerCommand::SendClose(reason)) => {
                        let frame = CloseFrame {
                            code: CloseCode::Normal,
                            reason: reason.into(),
                        };
                        let _ = socket.send(Message::Close(Some(frame))).await;
                        break;
                    }
                    None => break,
                },
                msg = socket.next() => match msg {
                    Some(Ok(Message::Text(text))) => {
                        let _ = frame_tx.send(text.to_string());
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = socket.send(Message::Pong(payload)).await;
                        let _ = ping_tx.send(());
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => {}
                },
            }
        }
        let _ = closed_tx.send(());
    });

    w.relay_url = Some(url);
    w.ws_server = Some(MockWsServer {
        commands: cmd_tx,
        received_frames: frame_rx,
        received_pings: ping_rx,
        peer_closed: Some(closed_rx),
        accepted_connections,
        task,
    });
}

#[given("an unreachable loopback relay address on 127.0.0.1")]
async fn given_unreachable_relay(w: &mut W) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    w.relay_url = Some(format!("ws://{address}").parse().unwrap());
}

#[given(expr = "a loopback HTTP server replying with status {int} and body {string}")]
async fn given_http_server(w: &mut W, status: u16, body: String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let url: RelayUrl = format!("ws://{address}").parse().unwrap();
    let (req_tx, req_rx) = oneshot::channel::<String>();

    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Status",
    };

    let task = tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut buf = [0_u8; 4096];
        let read = stream.read(&mut buf).await.unwrap_or(0);
        let raw_request = String::from_utf8_lossy(&buf[..read]).into_owned();
        let _ = req_tx.send(raw_request);

        let response = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/nostr+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
    });

    w.relay_url = Some(url.clone());
    w.http_server = Some(MockHttpServer {
        url,
        request: Some(req_rx),
        recorded_request: None,
        task,
    });
}

#[when("WebSocketTransport connects to the relay")]
async fn when_connects(w: &mut W) {
    let url = w.relay_url.clone().expect("relay url must be configured");
    match timeout(STEP_TIMEOUT, w.transport.connect(url))
        .await
        .expect("timed out connecting")
    {
        Ok(session) => {
            w.session = Some(session);
            w.connect_error = None;
        }
        Err(error) => {
            w.session = None;
            w.connect_error = Some(error);
        }
    }
}

#[when(expr = "the client writes a REQ for subscription {string} and kind {int}")]
async fn when_write_req(w: &mut W, subscription_id: String, kind: u16) {
    let session = w.session.as_ref().expect("connect first");
    timeout(
        STEP_TIMEOUT,
        session.connection.write(ClientMessage::Req {
            subscription_id,
            filters: vec![FilterSnapshot::new().kind(kind)],
        }),
    )
    .await
    .expect("timed out writing REQ")
    .expect("writing REQ should succeed");
}

#[when(expr = "the client writes a CLOSE for subscription {string}")]
async fn when_write_close(w: &mut W, subscription_id: String) {
    let session = w.session.as_ref().expect("connect first");
    timeout(
        STEP_TIMEOUT,
        session
            .connection
            .write(ClientMessage::Close { subscription_id }),
    )
    .await
    .expect("timed out writing CLOSE")
    .expect("writing CLOSE should succeed");
}

#[when(
    expr = "the relay sends an EVENT for subscription {string} with an invalid signature and content {string}"
)]
async fn when_relay_sends_invalid_sig_event(w: &mut W, subscription_id: String, content: String) {
    let frame = json!([
        "EVENT",
        subscription_id,
        {
            "id": "11".repeat(32),
            "pubkey": "22".repeat(32),
            "created_at": 1_700_000_000_u64,
            "kind": 1_u16,
            "tags": [],
            "content": content,
            "sig": "ff".repeat(64)
        }
    ])
    .to_string();
    let server = w.ws_server.as_ref().expect("ws server must be running");
    server
        .commands
        .send(ServerCommand::SendText(frame))
        .expect("send EVENT command to server");
}

#[when(expr = "the relay sends the raw text frame {string}")]
async fn when_relay_sends_raw_text(w: &mut W, raw_text: String) {
    let server = w.ws_server.as_ref().expect("ws server must be running");
    server
        .commands
        .send(ServerCommand::SendText(raw_text))
        .expect("send text command to server");
}

#[when(expr = "the relay sends a WebSocket close frame with reason {string}")]
async fn when_relay_sends_close(w: &mut W, reason: String) {
    let server = w.ws_server.as_ref().expect("ws server must be running");
    server
        .commands
        .send(ServerCommand::SendClose(reason))
        .expect("send close command to server");
}

#[when("the client closes the connection")]
async fn when_client_closes(w: &mut W) {
    let session = w.session.as_ref().expect("connect first");
    session.connection.close();
}

#[when("the client calls check_liveness on the connection")]
async fn when_client_checks_liveness(w: &mut W) {
    let session = w.session.as_ref().expect("connect first");
    session.connection.check_liveness();
}

#[then("the relay receives a WebSocket Ping and answers Pong")]
async fn then_relay_receives_ping(w: &mut W) {
    let server = w.ws_server.as_mut().expect("ws server must be running");
    timeout(STEP_TIMEOUT, server.received_pings.recv())
        .await
        .expect("timed out waiting for WebSocket Ping")
        .expect("server ping channel closed");
}

#[when("the client attaches a traffic callback")]
async fn when_attach_traffic(w: &mut W) {
    let session = w.session.as_ref().expect("connect first");
    let callback = make_traffic_callback(&w.traffic);
    timeout(STEP_TIMEOUT, session.connection.on_traffic(Some(callback)))
        .await
        .expect("timed out attaching traffic callback")
        .expect("attaching traffic callback should succeed");
}

#[when("the client detaches the traffic callback")]
async fn when_detach_traffic(w: &mut W) {
    let session = w.session.as_ref().expect("connect first");
    timeout(STEP_TIMEOUT, session.connection.on_traffic(None))
        .await
        .expect("timed out detaching traffic callback")
        .expect("detaching traffic callback should succeed");
}

#[when("WebSocketTransport fetches the NIP-11 document for that relay")]
async fn when_fetch_nip11(w: &mut W) {
    let url = w
        .http_server
        .as_ref()
        .expect("http server must be running")
        .url
        .clone();
    let result = timeout(STEP_TIMEOUT, w.transport.document(url))
        .await
        .expect("timed out fetching NIP-11 document");
    w.document_result = Some(result);
    if let Some(server) = w.http_server.as_mut()
        && let Some(req_rx) = server.request.take()
    {
        server.recorded_request = timeout(STEP_TIMEOUT, req_rx)
            .await
            .ok()
            .and_then(Result::ok);
    }
}

#[then("connecting succeeds")]
fn then_connect_succeeds(w: &mut W) {
    assert!(
        w.session.is_some(),
        "expected connection to succeed, got error: {:?}",
        w.connect_error
    );
}

#[then("connecting fails with a transport error")]
fn then_connect_fails(w: &mut W) {
    assert!(
        w.connect_error.is_some(),
        "expected connection to fail with TransportError"
    );
}

#[then("the relay receives the text frames")]
async fn then_relay_receives_frames(w: &mut W, step: &Step) {
    let expected: Vec<String> = step
        .table
        .as_ref()
        .expect("step requires a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("frame table must have one column");
            };
            unquote_cell(cell)
        })
        .collect();
    let server = w.ws_server.as_mut().expect("ws server must be running");
    let mut actual = Vec::with_capacity(expected.len());
    for _ in 0..expected.len() {
        let frame = timeout(STEP_TIMEOUT, server.received_frames.recv())
            .await
            .expect("timed out waiting for frame on server")
            .expect("server frame channel closed");
        actual.push(frame);
    }
    assert_eq!(actual, expected);
}

#[then(
    expr = "the incoming stream yields an EVENT for subscription {string} with content {string}"
)]
async fn then_incoming_event(w: &mut W, subscription_id: String, content: String) {
    let session = w.session.as_mut().expect("connect first");
    match recv_incoming(session).await {
        Ok(RelayMessage::Event {
            subscription_id: actual_sub,
            event,
        }) => {
            assert_eq!(actual_sub, subscription_id);
            assert_eq!(event.content, content);
        }
        other => panic!("expected RelayMessage::Event, got {other:?}"),
    }
}

#[then(expr = "the incoming stream yields an AUTH challenge {string}")]
async fn then_incoming_auth(w: &mut W, expected: String) {
    let session = w.session.as_mut().expect("connect first");
    assert_eq!(
        recv_incoming(session).await,
        Ok(RelayMessage::Auth {
            challenge: expected,
        })
    );
}

#[then(expr = "the incoming stream yields a NOTICE {string}")]
async fn then_incoming_notice(w: &mut W, expected: String) {
    let session = w.session.as_mut().expect("connect first");
    assert_eq!(
        recv_incoming(session).await,
        Ok(RelayMessage::Notice { message: expected })
    );
}

#[then(expr = "the incoming stream yields an EOSE for subscription {string}")]
async fn then_incoming_eose(w: &mut W, subscription_id: String) {
    let session = w.session.as_mut().expect("connect first");
    assert_eq!(
        recv_incoming(session).await,
        Ok(RelayMessage::Eose { subscription_id })
    );
}

#[then(expr = "the incoming stream yields an error containing {string}")]
async fn then_incoming_error_containing(w: &mut W, needle: String) {
    let session = w.session.as_mut().expect("connect first");
    match recv_incoming(session).await {
        Err(error) => assert!(
            error.to_string().contains(&needle),
            "expected error containing {needle:?}, got {error}"
        ),
        Ok(message) => panic!("expected TransportError, got {message:?}"),
    }
}

#[then("the relay observes the WebSocket disconnect")]
async fn then_relay_observes_disconnect(w: &mut W) {
    let server = w.ws_server.as_mut().expect("ws server must be running");
    let closed = server
        .peer_closed
        .take()
        .expect("disconnect receiver already consumed");
    timeout(STEP_TIMEOUT, closed)
        .await
        .expect("timed out waiting for peer disconnect")
        .expect("peer task dropped without signalling disconnect");
}

#[then(expr = "writing a CLOSE for subscription {string} fails with a transport error")]
async fn then_write_close_fails(w: &mut W, subscription_id: String) {
    let session = w.session.as_ref().expect("connect first");
    let result = timeout(
        STEP_TIMEOUT,
        session
            .connection
            .write(ClientMessage::Close { subscription_id }),
    )
    .await
    .expect("timed out waiting for failed write");
    assert!(result.is_err(), "expected write to fail, got {result:?}");
}

#[then("attaching a traffic callback fails with a transport error")]
async fn then_attach_traffic_fails(w: &mut W) {
    let session = w.session.as_ref().expect("connect first");
    let result = timeout(
        STEP_TIMEOUT,
        session.connection.on_traffic(Some(Arc::new(|_, _| {}))),
    )
    .await
    .expect("timed out waiting for failed on_traffic");
    assert!(
        result.is_err(),
        "expected on_traffic to fail on closed session, got {result:?}"
    );
}

#[then("every recorded traffic callback carried the relay URL")]
fn then_traffic_carried_relay_url(w: &mut W) {
    let expected = w.relay_url.as_ref().expect("relay url must be set");
    let records = w.traffic.lock().unwrap();
    assert!(!records.is_empty(), "expected at least one traffic record");
    for record in records.iter() {
        assert_eq!(&record.relay, expected);
    }
}

#[then("the recorded traffic observations in exact order are")]
fn then_traffic_observations_in_order(w: &mut W, step: &Step) {
    let expected: Vec<(String, String)> = step
        .table
        .as_ref()
        .expect("step requires a 2-column table")
        .rows
        .iter()
        .map(|row| {
            let [kind, text] = row.as_slice() else {
                panic!("traffic table must have 2 columns: kind | text");
            };
            (kind.clone(), unquote_cell(text))
        })
        .collect();
    let actual: Vec<(String, String)> = w
        .traffic
        .lock()
        .unwrap()
        .iter()
        .map(|record| (record.kind.clone(), record.text.clone()))
        .collect();
    assert_eq!(actual, expected);
}

#[then("the relay received all frames on a single connection")]
fn then_single_connection(w: &mut W) {
    let server = w.ws_server.as_ref().expect("ws server must be running");
    assert_eq!(server.accepted_connections.load(Ordering::SeqCst), 1);
}

#[then(expr = "the HTTP server received a GET request with Accept {string}")]
fn then_http_received_get_accept(w: &mut W, accept: String) {
    let raw = w
        .http_server
        .as_ref()
        .and_then(|server| server.recorded_request.as_deref())
        .expect("HTTP server did not record a request")
        .to_ascii_lowercase();
    assert!(
        raw.starts_with("get / http/1.1"),
        "expected GET / HTTP/1.1 request, got:\n{raw}"
    );
    let expected_header = format!("accept: {}", accept.to_ascii_lowercase());
    assert!(
        raw.contains(&expected_header),
        "expected header {expected_header:?} in:\n{raw}"
    );
}

#[then(expr = "the NIP-11 fetch returned JSON with {string} equal to {string}")]
fn then_nip11_json_string(w: &mut W, key: String, expected: String) {
    let doc = w
        .document_result
        .as_ref()
        .expect("fetch NIP-11 first")
        .as_ref()
        .expect("expected NIP-11 fetch to succeed")
        .as_ref()
        .expect("expected Some(json)");
    assert_eq!(doc.get(&key), Some(&JsonValue::String(expected)));
}

#[then(expr = "the NIP-11 fetch returned JSON with {string} equal to {int}")]
fn then_nip11_json_int(w: &mut W, key: String, expected: i64) {
    let doc = w
        .document_result
        .as_ref()
        .expect("fetch NIP-11 first")
        .as_ref()
        .expect("expected NIP-11 fetch to succeed")
        .as_ref()
        .expect("expected Some(json)");
    assert_eq!(doc.get(&key), Some(&json!(expected)));
}

#[then("the NIP-11 fetch returned None")]
fn then_nip11_none(w: &mut W) {
    let result = w.document_result.as_ref().expect("fetch NIP-11 first");
    assert_eq!(result, &Ok(None));
}

#[then(expr = "the NIP-11 fetch failed with a transport error containing {string}")]
fn then_nip11_err_containing(w: &mut W, needle: String) {
    match w.document_result.as_ref().expect("fetch NIP-11 first") {
        Err(error) => assert!(
            error.to_string().contains(&needle),
            "expected TransportError containing {needle:?}, got {error}"
        ),
        other => panic!("expected Err(TransportError), got {other:?}"),
    }
}

#[then("the NIP-11 fetch failed with a transport error")]
fn then_nip11_err(w: &mut W) {
    let result = w.document_result.as_ref().expect("fetch NIP-11 first");
    assert!(
        result.is_err(),
        "expected Err(TransportError), got {result:?}"
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
