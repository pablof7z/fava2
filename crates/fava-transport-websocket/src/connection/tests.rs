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
        let mut session = open(relay, Timings::DEFAULT).await.unwrap();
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
                check_liveness: Notify::new(),
                send_ping: Notify::new(),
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

struct ChannelSink {
    sent: mpsc::UnboundedSender<Message>,
    fail_ping: bool,
}

impl Sink<Message> for ChannelSink {
    type Error = Error;
    fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
    fn start_send(self: Pin<&mut Self>, item: Message) -> Result<(), Error> {
        if self.fail_ping && matches!(item, Message::Ping(_)) {
            return Err(Error::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "broken pipe",
            )));
        }
        let _ = self.sent.send(item);
        Ok(())
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
}

struct ChannelStream(mpsc::UnboundedReceiver<Result<Message, Error>>);

impl Stream for ChannelStream {
    type Item = Result<Message, Error>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.0).poll_recv(cx)
    }
}

struct StalledPingSink {
    ping_started: Option<oneshot::Sender<()>>,
    finish: Option<oneshot::Receiver<bool>>,
}

impl Sink<Message> for StalledPingSink {
    type Error = Error;
    fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
    fn start_send(mut self: Pin<&mut Self>, item: Message) -> Result<(), Error> {
        if matches!(item, Message::Ping(_))
            && let Some(started) = self.ping_started.take()
        {
            let _ = started.send(());
        }
        Ok(())
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        let Some(finish) = self.finish.as_mut() else {
            return Poll::Pending;
        };
        match Pin::new(finish).poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(true)) => {
                self.finish = None;
                Poll::Ready(Ok(()))
            }
            Poll::Ready(_) => {
                Poll::Ready(Err(Error::Io(std::io::Error::other("ping flush failed"))))
            }
        }
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
}

fn spawn_mock_session<S, R>(
    sink: S,
    stream: R,
    timings: Timings,
) -> (
    Connection,
    mpsc::Receiver<Result<RelayMessage, TransportError>>,
)
where
    S: Sink<Message, Error = Error> + Unpin + Send + 'static,
    R: Stream<Item = Result<Message, Error>> + Unpin + Send + 'static,
{
    let (commands, command_rx) = mpsc::channel(32);
    let (incoming, incoming_rx) = mpsc::channel(32);
    let (stopped, _) = watch::channel(false);
    let (control, _) = watch::channel(Control::Plain);
    let session = Arc::new(Session {
        relay: "ws://localhost".parse().unwrap(),
        stopped,
        control,
        switching: tokio::sync::Mutex::new(()),
        order: OnceLock::new(),
        check_liveness: Notify::new(),
        send_ping: Notify::new(),
    });
    run_writer(sink, command_rx, Arc::clone(&session));
    run_reader(
        stream,
        incoming,
        Arc::clone(&session),
        Liveness::new(timings),
        None,
    );
    (Connection { commands, session }, incoming_rx)
}

const FAST_TIMINGS: Timings = Timings {
    connect_deadline: Duration::from_millis(120),
    idle_ping_interval: Duration::from_millis(80),
    pong_timeout: Duration::from_millis(80),
};

#[tokio::test]
async fn idle_ping_pong_keeps_session_open_and_excludes_control_frames_from_on_traffic() {
    let (sent_tx, mut sent_rx) = mpsc::unbounded_channel();
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        ChannelSink {
            sent: sent_tx,
            fail_ping: false,
        },
        ChannelStream(in_rx),
        Timings {
            connect_deadline: Duration::from_millis(120),
            idle_ping_interval: Duration::from_millis(50),
            pong_timeout: Duration::from_millis(120),
        },
    );
    let records = Arc::new(Mutex::new(Vec::new()));
    connection
        .on_traffic(Some(recorder(&records)))
        .await
        .unwrap();

    // Multiple idle Ping/Pong cycles keep the session open without reporting control frames.
    for _ in 0..3 {
        let frame = tokio::time::timeout(Duration::from_secs(1), sent_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(frame, Message::Ping(_)));
        in_tx.send(Ok(Message::Pong(Default::default()))).unwrap();
    }

    // Regular inbound text still works and is the only traffic reported to on_traffic.
    in_tx
        .send(Ok(Message::Text(r#"["EOSE","still-alive"]"#.into())))
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), incoming.recv())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        RelayMessage::Eose {
            subscription_id: "still-alive".into(),
        }
    );
    assert_eq!(
        *records.lock().unwrap(),
        vec![r#"read ["EOSE","still-alive"]"#.to_owned()]
    );
    connection.close();
}

#[tokio::test]
async fn any_inbound_non_close_frame_resets_idle_and_satisfies_pending_probe() {
    let (sent_tx, mut sent_rx) = mpsc::unbounded_channel();
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        ChannelSink {
            sent: sent_tx,
            fail_ping: false,
        },
        ChannelStream(in_rx),
        Timings {
            connect_deadline: Duration::from_millis(120),
            idle_ping_interval: Duration::from_millis(120),
            pong_timeout: Duration::from_millis(80),
        },
    );

    // Unreadable text, binary, and server Ping each reset the 120 ms idle timer.
    for frame in [
        Message::Text("not json".into()),
        Message::Binary(vec![1, 2, 3].into()),
        Message::Ping(vec![9].into()),
    ] {
        tokio::time::sleep(Duration::from_millis(55)).await;
        in_tx.send(Ok(frame)).unwrap();
        tokio::task::yield_now().await;
        assert!(sent_rx.try_recv().is_err());
    }

    // Trigger an explicit probe; an inbound unreadable Text frame satisfies it without timeout.
    connection.check_liveness();
    let ping = tokio::time::timeout(Duration::from_secs(1), sent_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(ping, Message::Ping(_)));

    tokio::time::sleep(Duration::from_millis(25)).await;
    in_tx.send(Ok(Message::Text("unhandled".into()))).unwrap();

    // Past the original 80 ms probe deadline (but under the reset 120 ms idle window): still alive!
    tokio::time::sleep(Duration::from_millis(80)).await;
    in_tx
        .send(Ok(Message::Text(r#"["EOSE","ok"]"#.into())))
        .unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), incoming.recv())
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        RelayMessage::Eose {
            subscription_id: "ok".into(),
        }
    );
    connection.close();
}

#[tokio::test]
async fn silent_peer_times_out_after_idle_plus_pong_deadline() {
    let (sent_tx, mut sent_rx) = mpsc::unbounded_channel();
    let (_in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        ChannelSink {
            sent: sent_tx,
            fail_ping: false,
        },
        ChannelStream(in_rx),
        FAST_TIMINGS,
    );

    let frame = tokio::time::timeout(Duration::from_secs(1), sent_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(frame, Message::Ping(_)));

    let err = tokio::time::timeout(Duration::from_secs(1), incoming.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(err.to_string(), "WebSocket liveness timeout");
    assert!(
        connection
            .write(ClientMessage::Close {
                subscription_id: "after".into(),
            })
            .await
            .is_err()
    );
}

#[tokio::test]
async fn stalled_ping_write_is_bounded_by_pong_timeout() {
    let (ping_started_tx, ping_started_rx) = oneshot::channel();
    let (_in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        StalledPingSink {
            ping_started: Some(ping_started_tx),
            finish: None,
        },
        ChannelStream(in_rx),
        Timings {
            connect_deadline: Duration::from_secs(1),
            idle_ping_interval: Duration::from_secs(30),
            pong_timeout: Duration::from_millis(80),
        },
    );

    connection.check_liveness();
    tokio::time::timeout(Duration::from_secs(1), ping_started_rx)
        .await
        .unwrap()
        .unwrap();

    // Queue a write behind the stalled Ping write.
    let pending_write = tokio::spawn(connection.write(ClientMessage::Close {
        subscription_id: "stalled".into(),
    }));

    // Probe deadline fires, stops session, and unblocks pending write.
    let err = tokio::time::timeout(Duration::from_secs(1), incoming.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(err.to_string(), "WebSocket liveness timeout");
    assert!(
        tokio::time::timeout(Duration::from_secs(1), pending_write)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
}

#[tokio::test]
async fn immediate_ping_write_error_stops_session_without_waiting_for_pong_timeout() {
    let (sent_tx, _sent_rx) = mpsc::unbounded_channel();
    let (_in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        ChannelSink {
            sent: sent_tx,
            fail_ping: true,
        },
        ChannelStream(in_rx),
        Timings::DEFAULT,
    );

    connection.check_liveness();
    // Session ends immediately (incoming closes -> None) without waiting the 10 s pong_timeout.
    assert!(
        tokio::time::timeout(Duration::from_millis(200), incoming.recv())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        connection
            .write(ClientMessage::Close {
                subscription_id: "dead".into(),
            })
            .await
            .is_err()
    );
}

#[tokio::test]
async fn full_incoming_channel_does_not_deadlock_liveness_timeout_or_peer_close() {
    let (sent_tx, _sent_rx) = mpsc::unbounded_channel();
    let (in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        ChannelSink {
            sent: sent_tx,
            fail_ping: false,
        },
        ChannelStream(in_rx),
        Timings {
            connect_deadline: Duration::from_secs(1),
            idle_ping_interval: Duration::from_secs(30),
            pong_timeout: Duration::from_millis(60),
        },
    );

    // Fill all 32 slots of `incoming` plus 1 buffered `pending_incoming` frame.
    for i in 0..33 {
        in_tx
            .send(Ok(Message::Text(format!(r#"["EOSE","s{i}"]"#).into())))
            .unwrap();
    }
    for _ in 0..40 {
        tokio::task::yield_now().await;
    }

    // Trigger liveness probe and let it expire without draining `incoming`.
    connection.check_liveness();
    tokio::time::sleep(Duration::from_millis(120)).await;

    // Session stopped cleanly (writes fail immediately) without deadlocking on full `incoming`.
    assert!(
        tokio::time::timeout(
            Duration::from_secs(1),
            connection.write(ClientMessage::Close {
                subscription_id: "after-full".into(),
            })
        )
        .await
        .unwrap()
        .is_err()
    );

    // Draining the 32 queued items reaches channel close cleanly.
    let mut drained = 0;
    while tokio::time::timeout(Duration::from_secs(1), incoming.recv())
        .await
        .unwrap()
        .is_some()
    {
        drained += 1;
    }
    assert_eq!(drained, 32);
}

#[tokio::test]
async fn on_traffic_switch_preserves_liveness_deadlines_and_finishes_in_flight_ping() {
    let (ping_started_tx, ping_started_rx) = oneshot::channel();
    let (finish_tx, finish_rx) = oneshot::channel();
    let (_in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        StalledPingSink {
            ping_started: Some(ping_started_tx),
            finish: Some(finish_rx),
        },
        ChannelStream(in_rx),
        Timings {
            connect_deadline: Duration::from_secs(1),
            idle_ping_interval: Duration::from_secs(30),
            pong_timeout: Duration::from_millis(150),
        },
    );

    // Start probe at t = 0 (probe_deadline = 150 ms); Ping flush is paused mid-send.
    let started_at = Instant::now();
    connection.check_liveness();
    tokio::time::timeout(Duration::from_secs(1), ping_started_rx)
        .await
        .unwrap()
        .unwrap();

    // Wait 70 ms, then attach on_traffic while Ping is in flight.
    tokio::time::sleep(Duration::from_millis(70)).await;
    let records = Arc::new(Mutex::new(Vec::new()));
    let mut attach = tokio::spawn(connection.on_traffic(Some(recorder(&records))));
    tokio::task::yield_now().await;
    assert!(futures_util::poll!(&mut attach).is_pending());

    // Finish the in-flight Ping; attach completes and zero control frames were reported.
    finish_tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(1), attach)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(records.lock().unwrap().is_empty());

    // Original 150 ms probe deadline was preserved (did not reset to +150 ms after switch).
    let err = tokio::time::timeout(Duration::from_secs(1), incoming.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(err.to_string(), "WebSocket liveness timeout");
    assert!(
        started_at.elapsed() < Duration::from_millis(240),
        "probe deadline was unexpectedly reset on on_traffic switch: {:?}",
        started_at.elapsed()
    );
    assert!(records.lock().unwrap().is_empty());
}

#[tokio::test]
async fn check_liveness_burst_is_idempotent_and_does_not_reset_deadline() {
    let (sent_tx, mut sent_rx) = mpsc::unbounded_channel();
    let (_in_tx, in_rx) = mpsc::unbounded_channel();
    let (connection, mut incoming) = spawn_mock_session(
        ChannelSink {
            sent: sent_tx,
            fail_ping: false,
        },
        ChannelStream(in_rx),
        Timings {
            connect_deadline: Duration::from_secs(1),
            idle_ping_interval: Duration::from_secs(30),
            pong_timeout: Duration::from_millis(120),
        },
    );

    let started_at = Instant::now();
    connection.check_liveness();
    let first_ping = tokio::time::timeout(Duration::from_secs(1), sent_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(first_ping, Message::Ping(_)));

    // Burst calls 60 ms into the probe send 0 extra Pings and keep the 120 ms deadline.
    tokio::time::sleep(Duration::from_millis(60)).await;
    for _ in 0..5 {
        connection.check_liveness();
    }
    tokio::task::yield_now().await;
    assert!(sent_rx.try_recv().is_err());

    let err = tokio::time::timeout(Duration::from_secs(1), incoming.recv())
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(err.to_string(), "WebSocket liveness timeout");
    assert!(
        started_at.elapsed() < Duration::from_millis(200),
        "burst check_liveness pushed out deadline: {:?}",
        started_at.elapsed()
    );
    assert!(sent_rx.try_recv().is_err());
}

#[tokio::test]
async fn blackholed_tcp_accept_times_out_at_connect_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url: RelayUrl = format!("ws://{}", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    let _server = tokio::spawn(async move {
        // Accept TCP and stall forever without writing HTTP 101.
        let (_stream, _) = listener.accept().await.unwrap();
        std::future::pending::<()>().await;
    });

    let err = open(url, FAST_TIMINGS)
        .await
        .err()
        .expect("expected connect timeout");
    assert_eq!(err.to_string(), "WebSocket connect timed out");
}
