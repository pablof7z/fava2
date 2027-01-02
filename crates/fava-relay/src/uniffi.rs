//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! The module is public for the shared live wrappers another crate's projection names
//! ([`LiveConnection`], [`LiveConnectError`], [`LiveReqProgress`]); the exported methods stay
//! private to it.

use std::sync::Arc;

use fava_primitives::{PublicKey, RelayUrl};

use crate::{Connection, Relay, RelayDocument, ReqProgress, Transport, TransportError};

/// A transport Swift can hold: a Rust transport that its crate hands out as an
/// `Arc<dyn AnyTransport>`.
///
/// A transport crate implements it with an empty `impl AnyTransport for MyTransport {}`; the
/// transport behind it is the one `Transport` implementation, and Swift calls nothing on it.
#[uniffi::export]
pub trait AnyTransport: Transport {}

fava_uniffi::live!(
    /// A relay's connection state, live.
    pub LiveConnection, copy Connection
);

fava_uniffi::live!(
    /// Why a relay's last connection attempt failed, live: `nil` when the last attempt succeeded
    /// or none has been made.
    pub LiveConnectError, Option<TransportError>
);

fava_uniffi::live!(
    /// One relay REQ's current wire progress, live.
    pub LiveReqProgress, clone ReqProgress
);

/// The current result of fetching a relay's NIP-11 document.
#[derive(Clone, uniffi::Enum)]
pub enum RelayDocumentState {
    Loading,
    Available { document: Arc<RelayDocument> },
    Failed { message: String },
}

fava_uniffi::live!(
    /// A relay's NIP-11 document state, live.
    pub LiveRelayDocument, clone RelayDocumentState
);

#[fava_uniffi::export]
impl RelayDocument {
    #[uniffi::method(name = "name")]
    fn uniffi_name(&self) -> Option<String> {
        self.name().map(str::to_owned)
    }

    #[uniffi::method(name = "icon")]
    fn uniffi_icon(&self) -> Option<String> {
        self.icon().map(str::to_owned)
    }

    #[uniffi::method(name = "selfKey")]
    fn uniffi_self_key(&self) -> Option<PublicKey> {
        self.self_key
    }
}

#[fava_uniffi::export]
impl TransportError {
    #[uniffi::method(name = "description")]
    fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export]
impl Relay {
    /// The URL this relay connects to.
    #[uniffi::method(name = "url")]
    fn uniffi_url(&self) -> RelayUrl {
        self.url().clone()
    }

    /// The relay's connection state, live.
    #[uniffi::method(name = "connection")]
    fn uniffi_connection(&self) -> Arc<LiveConnection> {
        LiveConnection::new(self.connection())
    }

    /// Why the last connection attempt failed, live.
    #[uniffi::method(name = "connectError")]
    fn uniffi_connect_error(&self) -> Arc<LiveConnectError> {
        LiveConnectError::new(self.connect_error())
    }

    /// Fetches the NIP-11 document on first use and follows subsequent updates.
    #[uniffi::method(name = "nip11")]
    fn uniffi_nip11(&self) -> Arc<LiveRelayDocument> {
        LiveRelayDocument::new(self.nip11().map(|state| match state {
            None => RelayDocumentState::Loading,
            Some(Ok(document)) => RelayDocumentState::Available {
                document: Arc::new(document.clone()),
            },
            Some(Err(message)) => RelayDocumentState::Failed {
                message: message.clone(),
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};
    use tokio::sync::{Notify, mpsc};

    use super::*;
    use crate::{
        BoxFuture, ClientMessage, RelayMessage, ReqOptions, ReqState, TransportConnection,
        TransportSession,
    };

    struct Wakes(Notify);

    impl Wakes {
        fn new() -> Arc<Self> {
            Arc::new(Self(Notify::new()))
        }

        async fn next(&self) {
            tokio::time::timeout(Duration::from_secs(3), self.0.notified())
                .await
                .expect("listener woken in time");
        }
    }

    impl fava_uniffi::LiveListener for Wakes {
        fn changed<'life0, 'async_trait>(
            &'life0 self,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.0.notify_one();
            })
        }
    }

    struct ScriptedConnection {
        written: mpsc::UnboundedSender<ClientMessage>,
    }

    impl TransportConnection for ScriptedConnection {
        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let _ = self.written.send(message);
            Box::pin(async { Ok(()) })
        }

        fn close(&self) {}
    }

    struct ScriptedTransport {
        session: Mutex<Option<TransportSession>>,
    }

    impl Transport for ScriptedTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let session = self.session.lock().unwrap().take();
            Box::pin(
                async move { session.ok_or_else(|| TransportError::new("no session available")) },
            )
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct FailingTransport(String);

    impl Transport for FailingTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let message = self.0.clone();
            Box::pin(async move { Err(TransportError::new(message)) })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct DocumentTransport(Option<serde_json::Value>);

    impl Transport for DocumentTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            panic!("reading NIP-11 does not open a websocket")
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            let document = self.0.clone();
            Box::pin(async move { Ok(document) })
        }
    }

    #[tokio::test]
    async fn relay_projects_fetched_and_missing_nip11_documents() {
        for document in [
            Some(serde_json::json!({"name": "  Group relay  ", "icon": "https://example.test/a"})),
            None,
        ] {
            let expected_available = document.is_some();
            let relay = Relay::builder(
                RelayUrl::parse("wss://relay.example").unwrap(),
                Arc::new(DocumentTransport(document)),
                fava_event_model::EventInput {
                    record: Arc::new(|_, _| {}),
                    settled: Arc::new(|task| task()),
                },
            )
            .build();
            let live = relay.uniffi_nip11();
            let wakes = Wakes::new();
            let _listening = live.listen(wakes.clone());
            let state = loop {
                match live.snapshot() {
                    RelayDocumentState::Loading => wakes.next().await,
                    state => break state,
                }
            };
            match state {
                RelayDocumentState::Available { document } if expected_available => {
                    assert_eq!(document.uniffi_name().as_deref(), Some("Group relay"));
                    assert_eq!(
                        document.uniffi_icon().as_deref(),
                        Some("https://example.test/a")
                    );
                }
                RelayDocumentState::Failed { message } if !expected_available => {
                    assert_eq!(message, "relay serves no NIP-11 document");
                }
                _ => panic!("unexpected relay document result"),
            }
        }
    }

    #[test]
    fn transport_error_projects_its_description() {
        let error = TransportError::new("connection refused");
        assert_eq!(error.uniffi_description(), "connection refused");
    }

    #[tokio::test]
    async fn relay_and_req_progress_project_live_connection_eose_and_closed() {
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let (written_tx, mut written_rx) = mpsc::unbounded_channel();
        let (incoming_tx, incoming_rx) = mpsc::channel(8);
        let transport = Arc::new(ScriptedTransport {
            session: Mutex::new(Some(TransportSession {
                connection: Arc::new(ScriptedConnection {
                    written: written_tx,
                }),
                incoming: incoming_rx,
            })),
        });
        let relay = Relay::builder(
            url.clone(),
            transport,
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .req_debounce(Duration::ZERO)
        .build();

        assert_eq!(relay.uniffi_url(), url);
        let live_connection = relay.uniffi_connection();
        let live_error = relay.uniffi_connect_error();
        assert_eq!(live_connection.snapshot(), Connection::Disconnected);
        assert!(live_error.snapshot().is_none());

        let conn_wakes = Wakes::new();
        let _conn_listening = live_connection.listen(conn_wakes.clone());

        let req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        let live_progress = LiveReqProgress::new(req.progress());
        assert_eq!(
            live_progress.snapshot(),
            ReqProgress {
                state: ReqState::Pending,
                eose: false,
            }
        );
        let progress_wakes = Wakes::new();
        let _progress_listening = live_progress.listen(progress_wakes.clone());

        while live_connection.snapshot() != Connection::Connected {
            conn_wakes.next().await;
        }
        assert!(live_error.snapshot().is_none());

        let subscription_id = match tokio::time::timeout(Duration::from_secs(3), written_rx.recv())
            .await
            .expect("REQ written in time")
            .expect("writer open")
        {
            ClientMessage::Req {
                subscription_id, ..
            } => subscription_id,
            other => panic!("expected REQ, got {other:?}"),
        };

        while live_progress.snapshot().state != ReqState::Active {
            progress_wakes.next().await;
        }
        assert!(!live_progress.snapshot().eose);

        incoming_tx
            .send(Ok(RelayMessage::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
        while !live_progress.snapshot().eose {
            progress_wakes.next().await;
        }
        assert_eq!(
            live_progress.snapshot(),
            ReqProgress {
                state: ReqState::Active,
                eose: true,
            }
        );

        incoming_tx
            .send(Ok(RelayMessage::Closed {
                subscription_id,
                message: "restricted: members only".into(),
            }))
            .await
            .unwrap();
        while !matches!(live_progress.snapshot().state, ReqState::Closed(_)) {
            progress_wakes.next().await;
        }
        assert_eq!(
            live_progress.snapshot(),
            ReqProgress {
                state: ReqState::Closed("restricted: members only".into()),
                eose: false,
            }
        );
    }

    #[tokio::test]
    async fn relay_projects_live_connect_error_and_retrying_state() {
        let url = RelayUrl::parse("wss://unreachable.example").unwrap();
        let relay = Relay::builder(
            url,
            Arc::new(FailingTransport("dial refused".into())),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .req_debounce(Duration::ZERO)
        .build();

        let live_connection = relay.uniffi_connection();
        let live_error = relay.uniffi_connect_error();
        let conn_wakes = Wakes::new();
        let err_wakes = Wakes::new();
        let _conn_listening = live_connection.listen(conn_wakes.clone());
        let _err_listening = live_error.listen(err_wakes.clone());

        let _req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );

        while live_error.snapshot().is_none() {
            err_wakes.next().await;
        }
        assert_eq!(
            live_error
                .snapshot()
                .expect("connect error recorded")
                .uniffi_description(),
            "dial refused"
        );
        while live_connection.snapshot() != Connection::Retrying {
            conn_wakes.next().await;
        }
    }
}
