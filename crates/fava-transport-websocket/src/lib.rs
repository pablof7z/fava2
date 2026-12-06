//! The production WebSocket transport for [`fava_relay::Relay`].
#![doc = include_str!("../README.md")]

use std::time::Duration;

use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};

mod connection;
#[cfg(feature = "uniffi")]
mod uniffi;

const DOCUMENT_DEADLINE: Duration = Duration::from_secs(20);
pub(crate) const CONNECT_DEADLINE: Duration = Duration::from_secs(20);
pub(crate) const IDLE_PING_INTERVAL: Duration = Duration::from_secs(30);
pub(crate) const PONG_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Timings {
    pub(crate) connect_deadline: Duration,
    pub(crate) idle_ping_interval: Duration,
    pub(crate) pong_timeout: Duration,
}

impl Timings {
    pub(crate) const DEFAULT: Self = Self {
        connect_deadline: CONNECT_DEADLINE,
        idle_ping_interval: IDLE_PING_INTERVAL,
        pong_timeout: PONG_TIMEOUT,
    };
}

/// Concrete WebSocket transport injected by application assembly.
#[derive(Clone)]
pub struct WebSocketTransport {
    documents: reqwest::Client,
    timings: Timings,
}

impl Default for WebSocketTransport {
    fn default() -> Self {
        Self {
            documents: reqwest::Client::default(),
            timings: Timings::DEFAULT,
        }
    }
}

impl WebSocketTransport {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub(crate) fn with_timings(timings: Timings) -> Self {
        Self {
            documents: reqwest::Client::default(),
            timings,
        }
    }
}

impl Transport for WebSocketTransport {
    fn connect(
        &self,
        relay: fava_primitives::RelayUrl,
    ) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(connection::open(relay, self.timings))
    }

    fn document(
        &self,
        relay: fava_primitives::RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        let client = self.documents.clone();
        Box::pin(async move {
            let url = relay
                .as_str()
                .replacen("wss://", "https://", 1)
                .replacen("ws://", "http://", 1);
            let response = client
                .get(url)
                .header(reqwest::header::ACCEPT, "application/nostr+json")
                .timeout(DOCUMENT_DEADLINE)
                .send()
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            if response.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !response.status().is_success() {
                return Err(TransportError::new(format!(
                    "NIP-11 HTTP status {}",
                    response.status()
                )));
            }
            let body = response
                .bytes()
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            serde_json::from_slice(&body)
                .map(Some)
                .map_err(|error| TransportError::new(error.to_string()))
        })
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use fava_event_model::{EventInput, EventWithRelays};
    use fava_primitives::{Event, FilterSnapshot, KIND_AUTH, KIND_TEXT_NOTE, PublicKey, RelayUrl};
    use fava_relay::{
        AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
        AuthenticationPolicy, ClientMessage, Connection as RelayState, Relay, RelayAuthState,
        RelayMessage, ReqOptions, ReqState, SendOutcome,
    };
    use fava_test_support::TestAccount;
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value as JsonValue, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::{mpsc, oneshot, watch};
    use tokio_tungstenite::{accept_async, tungstenite::Message};

    struct GatedApprovePolicy {
        gate: watch::Receiver<bool>,
        account: TestAccount,
    }

    impl AuthenticationPolicy for GatedApprovePolicy {
        fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
            let mut gate = self.gate.clone();
            let expected = self.account.public_key();
            let signer = self.account.signer();
            Box::pin(async move {
                while !*gate.borrow_and_update() {
                    if gate.changed().await.is_err() {
                        return Some(AuthenticationDecision::Decline);
                    }
                }
                Some(if challenge.account == Some(expected) {
                    AuthenticationDecision::Authenticate { signer }
                } else {
                    AuthenticationDecision::Decline
                })
            })
        }
    }

    fn verify_auth_event(
        event: &Event,
        expected_pubkey: PublicKey,
        expected_relay: &RelayUrl,
        expected_challenge: &str,
    ) {
        assert_eq!(event.kind, KIND_AUTH);
        assert_eq!(event.pubkey, expected_pubkey);
        event
            .verify()
            .expect("NIP-42 AUTH event must carry a valid BIP-340 signature");
        let relay_tag = event
            .tags
            .iter()
            .find(|tag| tag.kind() == "relay")
            .and_then(|tag| tag.content());
        assert_eq!(relay_tag, Some(expected_relay.as_str()));
        let challenge_tag = event
            .tags
            .iter()
            .find(|tag| tag.kind() == "challenge")
            .and_then(|tag| tag.content());
        assert_eq!(challenge_tag, Some(expected_challenge));
    }

    async fn read_json_frame<S>(socket: &mut S) -> JsonValue
    where
        S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        loop {
            match socket.next().await.expect("socket ended unexpectedly") {
                Ok(Message::Text(text)) => {
                    return serde_json::from_str(text.as_ref()).expect("valid JSON frame");
                }
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                other => panic!("expected text frame, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn writes_a_nostr_frame_and_reads_a_relay_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            assert_eq!(
                socket.next().await.unwrap().unwrap().into_text().unwrap(),
                "[\"CLOSE\",\"records\"]"
            );
            socket
                .send(Message::Text("[\"EOSE\",\"records\"]".into()))
                .await
                .unwrap();
        });
        let transport = WebSocketTransport::new();
        let mut session = transport
            .connect(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        session
            .connection
            .write(ClientMessage::Close {
                subscription_id: "records".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            session.incoming.recv().await.unwrap().unwrap(),
            RelayMessage::Eose {
                subscription_id: "records".into()
            }
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn fetches_nip11_from_a_real_loopback_http_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            let read = stream.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..read]).to_ascii_lowercase();
            assert!(request.starts_with("get / http/1.1"));
            assert!(request.contains("accept: application/nostr+json"));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/nostr+json\r\nContent-Length: 18\r\nConnection: close\r\n\r\n{\"name\":\"fixture\"}").await.unwrap();
        });

        let document = WebSocketTransport::new()
            .document(format!("ws://{address}").parse().unwrap())
            .await
            .unwrap();
        assert_eq!(document, Some(serde_json::json!({"name": "fixture"})));
        server.await.unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 2048];
            assert!(stream.read(&mut request).await.unwrap() > 0);
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });
        assert_eq!(
            WebSocketTransport::new()
                .document(format!("ws://{address}").parse().unwrap())
                .await
                .unwrap(),
            None
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn nip42_loopback_websocket_authenticates_and_replays_req() {
        tokio::time::timeout(Duration::from_secs(10), async {
            let account = TestAccount::new("nip42-req-user");
            let author = TestAccount::new("nip42-req-author");
            let delivered_note = author.note("secret loopback note", 1_700_000_001).await;
            let expected_pubkey = account.public_key();

            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap();
            let (gate_tx, gate_rx) = watch::channel(false);

            let server_url = url.clone();
            let server_note = delivered_note.clone();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = accept_async(stream).await.unwrap();

                // Challenge immediately on connect.
                socket
                    .send(Message::Text(
                        json!(["AUTH", "live-challenge"]).to_string().into(),
                    ))
                    .await
                    .unwrap();

                // First REQ arrives before authentication: refuse with auth-required.
                let first_req = read_json_frame(&mut socket).await;
                assert_eq!(first_req[0], "REQ");
                let sub_id = first_req[1].as_str().unwrap().to_owned();
                socket
                    .send(Message::Text(
                        json!(["CLOSED", sub_id, "auth-required: auth needed"])
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                gate_tx.send_replace(true);

                // Client signs kind 22242 AUTH event and writes ["AUTH", <event>].
                let auth_frame = read_json_frame(&mut socket).await;
                assert_eq!(auth_frame[0], "AUTH");
                let auth_event: Event = serde_json::from_value(auth_frame[1].clone()).unwrap();
                verify_auth_event(&auth_event, expected_pubkey, &server_url, "live-challenge");

                socket
                    .send(Message::Text(
                        json!(["OK", auth_event.id, true, ""]).to_string().into(),
                    ))
                    .await
                    .unwrap();

                // Client automatically re-sends REQ on the authenticated socket.
                let retried_req = read_json_frame(&mut socket).await;
                assert_eq!(retried_req[0], "REQ");
                let retried_sub_id = retried_req[1].as_str().unwrap().to_owned();
                assert_eq!(retried_sub_id, sub_id);

                // Stream a real signed event and EOSE.
                socket
                    .send(Message::Text(
                        json!(["EVENT", retried_sub_id, server_note])
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                socket
                    .send(Message::Text(
                        json!(["EOSE", retried_sub_id]).to_string().into(),
                    ))
                    .await
                    .unwrap();

                // Dropping Req triggers CLOSE and clean disconnect.
                let close = read_json_frame(&mut socket).await;
                assert_eq!(close[0], "CLOSE");
                assert_eq!(close[1], retried_sub_id);
                assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
            });

            let (recorded_tx, mut recorded_rx) = mpsc::unbounded_channel::<EventWithRelays>();
            let policy: Arc<dyn AuthenticationPolicy> = Arc::new(GatedApprovePolicy {
                gate: gate_rx,
                account,
            });
            let relay = Relay::builder(
                url.clone(),
                Arc::new(WebSocketTransport::new()),
                EventInput {
                    record: Arc::new(move |record, _| {
                        let _ = recorded_tx.send(record);
                    }),
                    settled: Arc::new(|task| task()),
                },
            )
            .req_debounce(Duration::ZERO)
            .auth_policies(vec![policy])
            .build();

            let mut auth_state = relay.authentication();
            let req = relay.request(
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                ReqOptions::default().with_account(expected_pubkey),
            );

            while *auth_state.snapshot() != RelayAuthState::Authenticated(expected_pubkey) {
                auth_state.changed().await.unwrap();
            }

            let mut progress = req.progress();
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
            assert_eq!(progress.snapshot().state, ReqState::Active);

            let received = recorded_rx.recv().await.expect("expected signed event");
            assert_eq!(received.event.id, delivered_note.id);
            assert_eq!(received.event.content, "secret loopback note");
            assert!(received.relays.contains(&url));

            let mut connection = relay.connection();
            drop(req);
            while *connection.snapshot() != RelayState::Disconnected {
                connection.changed().await.unwrap();
            }
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn nip42_loopback_websocket_authenticates_and_retries_send() {
        tokio::time::timeout(Duration::from_secs(10), async {
            let account = TestAccount::new("nip42-send-user");
            let note = account.note("authenticated publish", 1_700_000_002).await;
            let expected_pubkey = account.public_key();

            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap();
            let (gate_tx, gate_rx) = watch::channel(false);
            let (retry_seen_tx, retry_seen_rx) = oneshot::channel();
            let (allow_ok_tx, allow_ok_rx) = oneshot::channel();

            let server_url = url.clone();
            let expected_note_id = note.id;
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = accept_async(stream).await.unwrap();

                // Challenge immediately on connect.
                socket
                    .send(Message::Text(
                        json!(["AUTH", "send-challenge"]).to_string().into(),
                    ))
                    .await
                    .unwrap();

                // First EVENT arrives before authentication: refuse with auth-required.
                let first_event = read_json_frame(&mut socket).await;
                assert_eq!(first_event[0], "EVENT");
                let sent: Event = serde_json::from_value(first_event[1].clone()).unwrap();
                assert_eq!(sent.id, expected_note_id);
                socket
                    .send(Message::Text(
                        json!(["OK", sent.id, false, "auth-required: publish requires auth"])
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                gate_tx.send_replace(true);

                // Client signs kind 22242 AUTH event and writes ["AUTH", <event>].
                let auth_frame = read_json_frame(&mut socket).await;
                assert_eq!(auth_frame[0], "AUTH");
                let auth_event: Event = serde_json::from_value(auth_frame[1].clone()).unwrap();
                verify_auth_event(&auth_event, expected_pubkey, &server_url, "send-challenge");

                socket
                    .send(Message::Text(
                        json!(["OK", auth_event.id, true, ""]).to_string().into(),
                    ))
                    .await
                    .unwrap();

                // Client automatically retries EVENT on the authenticated socket.
                let retried_event = read_json_frame(&mut socket).await;
                assert_eq!(retried_event[0], "EVENT");
                let retried: Event = serde_json::from_value(retried_event[1].clone()).unwrap();
                assert_eq!(retried.id, expected_note_id);

                // Let the client observe Authenticated(pk) before completing the send.
                let _ = retry_seen_tx.send(());
                let _ = allow_ok_rx.await;

                socket
                    .send(Message::Text(
                        json!(["OK", retried.id, true, "stored"]).to_string().into(),
                    ))
                    .await
                    .unwrap();
                assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
            });

            let (recorded_tx, mut recorded_rx) = mpsc::unbounded_channel::<EventWithRelays>();
            let policy: Arc<dyn AuthenticationPolicy> = Arc::new(GatedApprovePolicy {
                gate: gate_rx,
                account,
            });
            let relay = Relay::builder(
                url.clone(),
                Arc::new(WebSocketTransport::new()),
                EventInput {
                    record: Arc::new(move |record, _| {
                        let _ = recorded_tx.send(record);
                    }),
                    settled: Arc::new(|task| task()),
                },
            )
            .auth_policies(vec![policy])
            .build();

            let mut auth_state = relay.authentication();
            let send = relay.send(note.clone(), Some(expected_pubkey));

            retry_seen_rx.await.unwrap();
            while *auth_state.snapshot() != RelayAuthState::Authenticated(expected_pubkey) {
                auth_state.changed().await.unwrap();
            }
            let _ = allow_ok_tx.send(());

            assert_eq!(
                send.await,
                Some(SendOutcome::Accepted {
                    message: "stored".into(),
                })
            );
            let recorded = recorded_rx.recv().await.expect("expected accepted event");
            assert_eq!(recorded.event.id, note.id);
            assert!(recorded.relays.contains(&url));

            let mut connection = relay.connection();
            while *connection.snapshot() != RelayState::Disconnected {
                connection.changed().await.unwrap();
            }
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn silent_loopback_socket_recovers_via_ping_timeout_and_replays_req() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        tokio::time::timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap();
            let pings_seen = Arc::new(AtomicUsize::new(0));
            let pings_for_server = Arc::clone(&pings_seen);

            let server = tokio::spawn(async move {
                // Connection 1: answer REQ with EOSE, then silently ignore Ping frames.
                let (stream1, _) = listener.accept().await.unwrap();
                let mut socket1 = accept_async(stream1).await.unwrap();
                let req1 = read_json_frame(&mut socket1).await;
                assert_eq!(req1[0], "REQ");
                let sub_id = req1[1].as_str().unwrap().to_owned();
                socket1
                    .send(Message::Text(json!(["EOSE", sub_id]).to_string().into()))
                    .await
                    .unwrap();
                // Keep socket1 open and read raw TCP bytes without sending Pong frames
                // (note: tokio-tungstenite's accept_async auto-queues Pong when polling next(),
                // so unwrap the inner TcpStream after EOSE to model a true silent/half-open peer).
                let mut raw1 = socket1.into_inner();
                let mut buf = [0_u8; 256];
                // Wait for the client's masked WebSocket Ping frame (0x89).
                let n = raw1.read(&mut buf).await.unwrap();
                assert!(
                    n >= 2 && (buf[0] & 0x0F) == 0x09,
                    "expected Ping opcode 0x9"
                );
                pings_for_server.fetch_add(1, Ordering::AcqRel);
                // Stay silent until client tears down connection 1 and dials connection 2.
                let (stream2, _) = listener.accept().await.unwrap();
                drop(raw1);
                let mut socket2 = accept_async(stream2).await.unwrap();
                let req2 = read_json_frame(&mut socket2).await;
                assert_eq!(req2[0], "REQ");
                assert_eq!(req2[1], sub_id);
                socket2
                    .send(Message::Text(json!(["EOSE", sub_id]).to_string().into()))
                    .await
                    .unwrap();
                let close = read_json_frame(&mut socket2).await;
                assert_eq!(close[0], "CLOSE");
            });

            let transport = WebSocketTransport::with_timings(Timings {
                connect_deadline: Duration::from_secs(2),
                idle_ping_interval: Duration::from_millis(80),
                pong_timeout: Duration::from_millis(80),
            });
            let relay = Relay::builder(
                url,
                Arc::new(transport),
                EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .req_debounce(Duration::ZERO)
            .build();

            let mut conn = relay.connection();
            let req = relay.request(
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                ReqOptions::default(),
            );
            let mut progress = req.progress();
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
            assert_eq!(*conn.snapshot(), RelayState::Connected);

            // Silent connection 1 times out, resetting eose to false and leaving Connected.
            while progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
            assert_eq!(pings_seen.load(Ordering::Acquire), 1);

            // Relay reconnects, replays REQ, and regains eose = true on connection 2.
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
            assert_eq!(*conn.snapshot(), RelayState::Connected);

            drop(req);
            while *conn.snapshot() != RelayState::Disconnected {
                conn.changed().await.unwrap();
            }
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn quiet_responsive_loopback_relay_stays_connected_across_idle_pings() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        tokio::time::timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap();
            let connects = Arc::new(AtomicUsize::new(0));
            let pongs_sent = Arc::new(AtomicUsize::new(0));
            let connects_server = Arc::clone(&connects);
            let pongs_server = Arc::clone(&pongs_sent);
            let (three_pongs_tx, three_pongs_rx) = oneshot::channel();

            let server = tokio::spawn(async move {
                let mut three_pongs_tx = Some(three_pongs_tx);
                let (stream, _) = listener.accept().await.unwrap();
                connects_server.fetch_add(1, Ordering::AcqRel);
                let mut socket = accept_async(stream).await.unwrap();
                let req = read_json_frame(&mut socket).await;
                assert_eq!(req[0], "REQ");
                socket
                    .send(Message::Text(json!(["EOSE", req[1]]).to_string().into()))
                    .await
                    .unwrap();
                while let Some(Ok(msg)) = socket.next().await {
                    match msg {
                        Message::Ping(payload) => {
                            socket.send(Message::Pong(payload)).await.unwrap();
                            if pongs_server.fetch_add(1, Ordering::AcqRel) + 1 == 3
                                && let Some(tx) = three_pongs_tx.take()
                            {
                                let _ = tx.send(());
                            }
                        }
                        Message::Text(text) if text.contains("\"CLOSE\"") => break,
                        _ => {}
                    }
                }
            });

            let transport = WebSocketTransport::with_timings(Timings {
                connect_deadline: Duration::from_secs(2),
                idle_ping_interval: Duration::from_millis(50),
                pong_timeout: Duration::from_millis(100),
            });
            let relay = Relay::builder(
                url,
                Arc::new(transport),
                EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .req_debounce(Duration::ZERO)
            .build();

            let req = relay.request(
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                ReqOptions::default(),
            );
            let mut progress = req.progress();
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }

            three_pongs_rx.await.unwrap();
            assert_eq!(connects.load(Ordering::Acquire), 1);
            assert_eq!(*relay.connection().snapshot(), RelayState::Connected);
            assert!(progress.snapshot().eose);

            drop(req);
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn blackholed_dial_timeout_sets_connect_error_and_retrying_on_relay() {
        tokio::time::timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap();
            let server = tokio::spawn(async move {
                let (_stream, _) = listener.accept().await.unwrap();
                std::future::pending::<()>().await;
            });

            let transport = WebSocketTransport::with_timings(Timings {
                connect_deadline: Duration::from_millis(80),
                idle_ping_interval: Duration::from_secs(30),
                pong_timeout: Duration::from_secs(10),
            });
            let relay = Relay::builder(
                url,
                Arc::new(transport),
                EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .build();

            let mut conn = relay.connection();
            let _req = relay.request(
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                ReqOptions::default(),
            );
            while *conn.snapshot() != RelayState::Retrying {
                conn.changed().await.unwrap();
            }
            let err = relay
                .connect_error()
                .snapshot()
                .as_ref()
                .clone()
                .expect("expected connect_error after dial timeout");
            assert_eq!(err.to_string(), "WebSocket connect timed out");
            server.abort();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn relay_check_connection_triggers_immediate_probe_and_fast_recovery() {
        tokio::time::timeout(Duration::from_secs(5), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap();

            let server = tokio::spawn(async move {
                let (stream1, _) = listener.accept().await.unwrap();
                let mut socket1 = accept_async(stream1).await.unwrap();
                let req1 = read_json_frame(&mut socket1).await;
                let sub_id = req1[1].as_str().unwrap().to_owned();
                socket1
                    .send(Message::Text(json!(["EOSE", sub_id]).to_string().into()))
                    .await
                    .unwrap();
                // Go silent on raw TCP; expect immediate Ping from check_connection().
                let mut raw1 = socket1.into_inner();
                let mut buf = [0_u8; 256];
                let n = raw1.read(&mut buf).await.unwrap();
                assert!(
                    n >= 2 && (buf[0] & 0x0F) == 0x09,
                    "expected Ping opcode 0x9"
                );

                let (stream2, _) = listener.accept().await.unwrap();
                drop(raw1);
                let mut socket2 = accept_async(stream2).await.unwrap();
                let req2 = read_json_frame(&mut socket2).await;
                assert_eq!(req2[0], "REQ");
                assert_eq!(req2[1], sub_id);
                socket2
                    .send(Message::Text(json!(["EOSE", sub_id]).to_string().into()))
                    .await
                    .unwrap();
                let _ = read_json_frame(&mut socket2).await;
            });

            // Long 60 s idle interval proves check_connection() initiated the probe immediately.
            let transport = WebSocketTransport::with_timings(Timings {
                connect_deadline: Duration::from_secs(2),
                idle_ping_interval: Duration::from_secs(60),
                pong_timeout: Duration::from_millis(80),
            });
            let relay = Relay::builder(
                url,
                Arc::new(transport),
                EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .req_debounce(Duration::ZERO)
            .build();

            let req = relay.request(
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                ReqOptions::default(),
            );
            let mut progress = req.progress();
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }

            relay.check_connection();
            while progress.snapshot().eose {
                progress.changed().await.unwrap();
            }
            while !progress.snapshot().eose {
                progress.changed().await.unwrap();
            }

            drop(req);
            server.await.unwrap();
        })
        .await
        .unwrap();
    }
}
