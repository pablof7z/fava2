use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use fava_event_model::EventInput;
use fava_primitives::FilterSnapshot;
use fava_relay::{Connection as RelayState, Relay};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;

use super::*;

fn recorder(records: &Arc<Mutex<Vec<String>>>) -> TrafficCallback {
    let records = Arc::clone(records);
    Arc::new(move |relay, traffic| {
        assert!(relay.as_str().starts_with("ws://"));
        records.lock().unwrap().push(match traffic {
            Traffic::Sending(text) => format!("send {text}"),
            Traffic::Sent => "sent".into(),
            Traffic::SendFailed(error) => format!("failed {error}"),
            Traffic::Received(text) => format!("read {text}"),
        });
    })
}

#[tokio::test]
async fn attaches_and_detaches_on_the_same_socket_and_sees_undecodable_raw_text() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay = format!("ws://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let peer = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            for name in ["before", "recorded", "after", "again"] {
                assert_eq!(
                    socket.next().await.unwrap().unwrap().into_text().unwrap(),
                    format!(r#"["CLOSE","{name}"]"#)
                );
                if name == "recorded" {
                    socket
                        .send(Message::Text(" [\"UNKNOWN\", \"unaltered\"] ".into()))
                        .await
                        .unwrap();
                    socket.send(Message::Text("not json".into())).await.unwrap();
                }
                socket
                    .send(Message::Text(format!(r#"["EOSE","{name}"]"#).into()))
                    .await
                    .unwrap();
            }
            assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
        });
        let mut session = open(relay).await.unwrap();
        let records = Arc::new(Mutex::new(Vec::new()));
        for name in ["before", "recorded", "after", "again"] {
            if name == "recorded" || name == "again" {
                session
                    .connection
                    .on_traffic(Some(recorder(&records)))
                    .await
                    .unwrap();
            }
            session
                .connection
                .write(ClientMessage::Close {
                    subscription_id: name.into(),
                })
                .await
                .unwrap();
            assert_eq!(
                session.incoming.recv().await.unwrap().unwrap(),
                RelayMessage::Eose {
                    subscription_id: name.into()
                }
            );
            if name == "recorded" || name == "again" {
                session.connection.on_traffic(None).await.unwrap();
            }
            if name == "before" {
                assert!(records.lock().unwrap().is_empty());
            }
        }
        let records = records.lock().unwrap().clone();
        assert_eq!(
            records
                .iter()
                .filter(|line| line.starts_with("read "))
                .cloned()
                .collect::<Vec<_>>(),
            [
                "read  [\"UNKNOWN\", \"unaltered\"] ",
                "read not json",
                "read [\"EOSE\",\"recorded\"]",
                "read [\"EOSE\",\"again\"]",
            ]
        );
        assert_eq!(
            records
                .iter()
                .filter(|line| line.starts_with("send "))
                .cloned()
                .collect::<Vec<_>>(),
            [
                "send [\"CLOSE\",\"recorded\"]",
                "send [\"CLOSE\",\"again\"]",
            ]
        );
        assert_eq!(records.iter().filter(|line| *line == "sent").count(), 2);
        assert_eq!(records.first().unwrap(), "send [\"CLOSE\",\"recorded\"]");
        session.connection.close();
        peer.await.unwrap();
        assert!(
            session
                .connection
                .on_traffic(Some(Arc::new(|_, _| {})))
                .await
                .is_err()
        );
        assert!(
            session
                .connection
                .write(ClientMessage::Close {
                    subscription_id: "closed".into()
                })
                .await
                .is_err()
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn retained_active_handle_does_not_keep_an_idle_relay_socket_open() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let peer = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            let req: serde_json::Value = serde_json::from_str(
                socket
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .into_text()
                    .unwrap()
                    .as_ref(),
            )
            .unwrap();
            socket
                .send(Message::Text(
                    serde_json::json!(["EOSE", req[1]]).to_string().into(),
                ))
                .await
                .unwrap();
            let close: serde_json::Value = serde_json::from_str(
                socket
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .into_text()
                    .unwrap()
                    .as_ref(),
            )
            .unwrap();
            assert_eq!(close[0], "CLOSE");
            assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
        });
        let relay = Relay::builder(
            url,
            Arc::new(crate::WebSocketTransport::new()),
            EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .build();
        assert!(relay.transport().is_none());
        let req = relay.request(
            vec![FilterSnapshot::new().kind(fava_primitives::KIND_TEXT_NOTE)],
            Default::default(),
        );
        let mut progress = req.progress();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
        let retained = relay.transport().unwrap();
        let mut state = relay.connection();
        drop(req);
        while *state.snapshot() != RelayState::Disconnected {
            state.changed().await.unwrap();
        }
        assert!(relay.transport().is_none());
        peer.await.unwrap();
        assert!(
            retained
                .on_traffic(Some(Arc::new(|_, _| {})))
                .await
                .is_err()
        );
        assert!(
            retained
                .write(ClientMessage::Close {
                    subscription_id: "closed".into()
                })
                .await
                .is_err()
        );
    })
    .await
    .unwrap();
}

struct GatedSink {
    started: Option<oneshot::Sender<()>>,
    finish: oneshot::Receiver<bool>,
}

impl Sink<Message> for GatedSink {
    type Error = Error;
    fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
    fn start_send(mut self: Pin<&mut Self>, _: Message) -> Result<(), Error> {
        self.started.take().unwrap().send(()).unwrap();
        Ok(())
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        match Pin::new(&mut self.finish).poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(true)) => Poll::Ready(Ok(())),
            Poll::Ready(_) => {
                Poll::Ready(Err(Error::Io(std::io::Error::other("test write failed"))))
            }
        }
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn switching_finishes_the_existing_write_with_its_original_observer() {
    for outcome in [Some(true), Some(false), None] {
        tokio::time::timeout(Duration::from_secs(5), async {
            let (stopped, _) = watch::channel(false);
            let (control, _) = watch::channel(Control::Plain);
            let session = Arc::new(Session {
                relay: "ws://localhost".parse().unwrap(),
                stopped,
                control,
                switching: tokio::sync::Mutex::new(()),
                order: OnceLock::new(),
            });
            let (commands, command_rx) = mpsc::channel(1);
            let connection = Connection {
                commands,
                session: Arc::clone(&session),
            };
            let (started, writing) = oneshot::channel();
            let (finish, finished) = oneshot::channel();
            run_writer(
                GatedSink {
                    started: Some(started),
                    finish: finished,
                },
                command_rx,
                Arc::clone(&session),
            );
            let (read_switched, mut observed_switch) = mpsc::unbounded_channel();
            let mut reader_control = session.control.subscribe();
            let reader = tokio::spawn(async move {
                loop {
                    let control = reader_control.borrow_and_update().clone();
                    match control {
                        Control::Stopped => return,
                        Control::Observe { applied, .. } => {
                            if let Some(ready) = applied.reader.lock().unwrap().take() {
                                let _ = ready.send(());
                            }
                            read_switched.send(()).unwrap();
                        }
                        Control::Plain => {}
                    }
                    if reader_control.changed().await.is_err() {
                        return;
                    }
                }
            });
            let records = Arc::new(Mutex::new(Vec::new()));
            connection
                .on_traffic(Some(recorder(&records)))
                .await
                .unwrap();
            observed_switch.recv().await.unwrap();
            let write = tokio::spawn(connection.write(ClientMessage::Close {
                subscription_id: "pending".into(),
            }));
            writing.await.unwrap();
            let mut detach = tokio::spawn(connection.on_traffic(None));
            observed_switch.recv().await.unwrap();
            assert!(futures_util::poll!(&mut detach).is_pending());
            let succeeds = outcome == Some(true);
            if let Some(succeeds) = outcome {
                finish.send(succeeds).unwrap();
            } else {
                connection.close();
            }
            assert_eq!(write.await.unwrap().is_ok(), succeeds);
            assert_eq!(detach.await.unwrap().is_ok(), succeeds);
            let records = records.lock().unwrap().clone();
            assert_eq!(records[0], "send [\"CLOSE\",\"pending\"]");
            if succeeds {
                assert_eq!(records[1], "sent");
            } else if outcome.is_some() {
                assert_eq!(records[1], "failed IO error: test write failed");
            } else {
                assert_eq!(records[1], "failed WebSocket connection is closed");
            }
            connection.close();
            reader.await.unwrap();
        })
        .await
        .unwrap();
    }
}
