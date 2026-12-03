use std::sync::{Arc, Mutex, OnceLock};

use fava_primitives::RelayUrl;
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Traffic, TrafficCallback, TransportConnection,
    TransportError, TransportSession, decode, encode,
};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{Error, Message};

use crate::Timings;

struct Command {
    message: ClientMessage,
    completed: oneshot::Sender<Result<(), TransportError>>,
}

/// Only monitored loops have this value. The lock serializes callbacks, not stored traffic.
struct Monitor {
    callback: TrafficCallback,
    relay: RelayUrl,
    order: Arc<Mutex<()>>,
}

trait Observe: Send + Sync {
    fn sending(&self, text: &str);
    fn finished(&self, result: &Result<(), TransportError>);
    fn received(&self, text: &str);
}

struct Plain;

impl Observe for Plain {
    #[inline(always)]
    fn sending(&self, _: &str) {}
    #[inline(always)]
    fn finished(&self, _: &Result<(), TransportError>) {}
    #[inline(always)]
    fn received(&self, _: &str) {}
}

impl Observe for Arc<Monitor> {
    fn sending(&self, text: &str) {
        let _order = self.order.lock().unwrap();
        (self.callback)(&self.relay, Traffic::Sending(text));
    }

    fn finished(&self, result: &Result<(), TransportError>) {
        let _order = self.order.lock().unwrap();
        (self.callback)(
            &self.relay,
            match result {
                Ok(()) => Traffic::Sent,
                Err(error) => Traffic::SendFailed(error),
            },
        );
    }

    fn received(&self, text: &str) {
        let _order = self.order.lock().unwrap();
        (self.callback)(&self.relay, Traffic::Received(text));
    }
}

struct Applied {
    reader: Mutex<Option<oneshot::Sender<()>>>,
    writer: Mutex<Option<oneshot::Sender<()>>>,
}

#[derive(Clone)]
enum Control {
    Plain,
    Observe {
        monitor: Option<Arc<Monitor>>,
        applied: Arc<Applied>,
    },
    Stopped,
}

struct Session {
    relay: RelayUrl,
    stopped: watch::Sender<bool>,
    control: watch::Sender<Control>,
    switching: tokio::sync::Mutex<()>,
    order: OnceLock<Arc<Mutex<()>>>,
    check_liveness: Notify,
    send_ping: Notify,
}

struct Liveness {
    timings: Timings,
    idle_deadline: Instant,
    probe_deadline: Option<Instant>,
}

impl Liveness {
    fn new(timings: Timings) -> Self {
        Self {
            timings,
            idle_deadline: Instant::now() + timings.idle_ping_interval,
            probe_deadline: None,
        }
    }

    fn next_deadline(&self) -> Instant {
        self.probe_deadline.unwrap_or(self.idle_deadline)
    }

    fn note_activity(&mut self) {
        self.probe_deadline = None;
        self.idle_deadline = Instant::now() + self.timings.idle_ping_interval;
    }

    /// Starts a probe if none is already pending. Returns `true` when a new probe started.
    fn start_probe(&mut self) -> bool {
        if self.probe_deadline.is_some() {
            return false;
        }
        self.probe_deadline = Some(Instant::now() + self.timings.pong_timeout);
        true
    }
}

impl Session {
    fn stop(&self) {
        self.stopped.send_replace(true);
        self.control.send_replace(Control::Stopped);
    }
}

struct Connection {
    commands: mpsc::Sender<Command>,
    session: Arc<Session>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.session.stop();
    }
}

fn closed() -> TransportError {
    TransportError::new("WebSocket connection is closed")
}

impl TransportConnection for Connection {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let commands = self.commands.clone();
        let mut stopped = self.session.stopped.subscribe();
        Box::pin(async move {
            let (completed, result) = oneshot::channel();
            tokio::select! {
                _ = stopped.changed() => return Err(closed()),
                sent = commands.send(Command { message, completed }) => {
                    sent.map_err(|_| closed())?;
                }
            }
            tokio::select! {
                _ = stopped.changed() => Err(closed()),
                result = result => result.map_err(|_| TransportError::new("WebSocket write task ended"))?,
            }
        })
    }

    fn close(&self) {
        self.session.stop();
    }

    fn check_liveness(&self) {
        if !*self.session.stopped.borrow() {
            self.session.check_liveness.notify_one();
        }
    }

    fn on_traffic(
        &self,
        callback: Option<TrafficCallback>,
    ) -> BoxFuture<Result<(), TransportError>> {
        let session = Arc::clone(&self.session);
        Box::pin(async move {
            let _switching = session.switching.lock().await;
            let mut stopped = session.stopped.subscribe();
            if *stopped.borrow() {
                return Err(closed());
            }
            let (reader, read_applied) = oneshot::channel();
            let (writer, write_applied) = oneshot::channel();
            let next = Control::Observe {
                monitor: callback.map(|callback| {
                    Arc::new(Monitor {
                        callback,
                        relay: session.relay.clone(),
                        order: Arc::clone(session.order.get_or_init(|| Arc::new(Mutex::new(())))),
                    })
                }),
                applied: Arc::new(Applied {
                    reader: Mutex::new(Some(reader)),
                    writer: Mutex::new(Some(writer)),
                }),
            };
            if !session.control.send_if_modified(|control| {
                if matches!(control, Control::Stopped) {
                    return false;
                }
                *control = next.clone();
                true
            }) {
                return Err(closed());
            }
            tokio::select! {
                _ = stopped.changed() => Err(closed()),
                result = async {
                    read_applied.await.map_err(|_| closed())?;
                    write_applied.await.map_err(|_| closed())
                } => result,
            }
        })
    }
}

/// Sends one WebSocket Ping frame without invoking `on_traffic` (docs/specs/relays.md A63).
/// Returns `true` to continue the write loop or `false` when control changed or the session stopped.
async fn send_ping<S: Sink<Message, Error = Error> + Unpin>(
    sink: &mut S,
    control: &mut watch::Receiver<Control>,
    session: &Session,
) -> bool {
    let sending = sink.send(Message::Ping(Default::default()));
    tokio::pin!(sending);
    let result = tokio::select! {
        _ = control.changed() => {
            // Changing monitoring must not cancel a partly written Ping frame.
            let mut stopped = session.stopped.subscribe();
            let result = if *stopped.borrow() {
                Err(())
            } else {
                tokio::select! {
                    _ = stopped.changed() => Err(()),
                    result = &mut sending => result.map_err(|_| ()),
                }
            };
            if result.is_err() {
                session.stop();
            }
            return false;
        }
        result = &mut sending => result.map_err(|_| ()),
    };
    if result.is_err() {
        session.stop();
        return false;
    }
    true
}

/// One implementation, statically specialized for plain or monitored socket I/O. Switching
/// returns to the outer loop only through the control branch already selected by the socket task.
async fn write_loop<S: Sink<Message, Error = Error> + Unpin, O: Observe>(
    sink: &mut S,
    commands: &mut mpsc::Receiver<Command>,
    control: &mut watch::Receiver<Control>,
    session: &Session,
    observer: &O,
) {
    loop {
        let command = tokio::select! {
            biased;
            _ = control.changed() => return,
            _ = session.send_ping.notified() => {
                if !send_ping(sink, control, session).await {
                    return;
                }
                continue;
            }
            command = commands.recv() => command,
        };
        let Some(Command { message, completed }) = command else {
            session.stop();
            return;
        };
        let text = match encode(&message) {
            Ok(text) => text,
            Err(error) => {
                let _ = completed.send(Err(TransportError::new(error.to_string())));
                session.stop();
                return;
            }
        };
        observer.sending(&text);
        let sending = sink.send(Message::Text(text.into()));
        tokio::pin!(sending);
        let result = tokio::select! {
            _ = control.changed() => {
                // Changing monitoring must not cancel a partly written message. Finish it
                // with its original observer before acknowledging the mode change.
                let mut stopped = session.stopped.subscribe();
                let result = if *stopped.borrow() {
                    Err(closed())
                } else {
                    tokio::select! {
                        _ = stopped.changed() => Err(closed()),
                        result = &mut sending => result.map_err(|error| TransportError::new(error.to_string())),
                    }
                };
                observer.finished(&result);
                let failed = result.is_err();
                let _ = completed.send(result);
                if failed {
                    session.stop();
                }
                return;
            }
            result = &mut sending => result.map_err(|error| TransportError::new(error.to_string())),
        };
        observer.finished(&result);
        let failed = result.is_err();
        let _ = completed.send(result);
        if failed {
            session.stop();
            return;
        }
    }
}

async fn read_loop<S: Stream<Item = Result<Message, Error>> + Unpin, O: Observe>(
    stream: &mut S,
    incoming: &mpsc::Sender<Result<RelayMessage, TransportError>>,
    control: &mut watch::Receiver<Control>,
    session: &Session,
    observer: &O,
    liveness: &mut Liveness,
    pending_incoming: &mut Option<RelayMessage>,
) {
    loop {
        if pending_incoming.is_some() {
            tokio::select! {
                biased;
                _ = control.changed() => return,
                permit = incoming.reserve() => match permit {
                    Ok(permit) => {
                        let message = pending_incoming
                            .take()
                            .expect("pending_incoming checked Some");
                        permit.send(Ok(message));
                    }
                    Err(_) => {
                        session.stop();
                        return;
                    }
                },
                _ = session.check_liveness.notified() => {
                    if liveness.start_probe() {
                        session.send_ping.notify_one();
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(liveness.next_deadline()) => {
                    if liveness.probe_deadline.is_some() {
                        session.stop();
                        let _ = incoming
                            .try_send(Err(TransportError::new("WebSocket liveness timeout")));
                        return;
                    }
                    if liveness.start_probe() {
                        session.send_ping.notify_one();
                    }
                    continue;
                }
            }
        }

        enum ReadEvent {
            ControlChanged,
            Frame(Option<Result<Message, Error>>),
            CheckLiveness,
            Deadline,
        }
        let next_deadline = liveness.next_deadline();
        let event = tokio::select! {
            biased;
            _ = control.changed() => ReadEvent::ControlChanged,
            message = stream.next() => ReadEvent::Frame(message),
            _ = session.check_liveness.notified() => ReadEvent::CheckLiveness,
            _ = tokio::time::sleep_until(next_deadline) => ReadEvent::Deadline,
        };
        match event {
            ReadEvent::ControlChanged => return,
            ReadEvent::CheckLiveness => {
                if liveness.start_probe() {
                    session.send_ping.notify_one();
                }
            }
            ReadEvent::Deadline => {
                if liveness.probe_deadline.is_some() {
                    session.stop();
                    let _ =
                        incoming.try_send(Err(TransportError::new("WebSocket liveness timeout")));
                    return;
                }
                if liveness.start_probe() {
                    session.send_ping.notify_one();
                }
            }
            ReadEvent::Frame(message) => match message {
                Some(Ok(Message::Close(frame))) => {
                    session.stop();
                    let _ = incoming.try_send(Err(TransportError::new(
                        frame
                            .map(|frame| frame.reason.to_string())
                            .unwrap_or_else(|| "WebSocket closed".into()),
                    )));
                    return;
                }
                Some(Err(error)) => {
                    session.stop();
                    let _ = incoming.try_send(Err(TransportError::new(error.to_string())));
                    return;
                }
                None => {
                    session.stop();
                    let _ = incoming.try_send(Err(TransportError::new("WebSocket stream ended")));
                    return;
                }
                Some(Ok(Message::Text(text))) => {
                    liveness.note_activity();
                    observer.received(text.as_str());
                    if let Ok(Some(message)) = decode(text.as_str()) {
                        *pending_incoming = Some(message);
                    }
                }
                Some(Ok(_)) => {
                    // Binary, Ping, Pong, or raw Frame: counts as inbound liveness;
                    // control frames are never passed to `on_traffic` (docs/specs/relays.md A63).
                    liveness.note_activity();
                }
            },
        }
    }
}

pub(super) async fn open(
    relay: RelayUrl,
    timings: Timings,
) -> Result<TransportSession, TransportError> {
    let (socket, _) = tokio::time::timeout(
        timings.connect_deadline,
        tokio_tungstenite::connect_async(relay.as_str()),
    )
    .await
    .map_err(|_| TransportError::new("WebSocket connect timed out"))?
    .map_err(|error| TransportError::new(error.to_string()))?;
    let (sink, stream) = socket.split();
    let (commands, command_rx) = mpsc::channel(32);
    let (incoming, incoming_rx) = mpsc::channel(32);
    let (stopped, _) = watch::channel(false);
    let (control, _) = watch::channel(Control::Plain);
    let session = Arc::new(Session {
        relay,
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

    Ok(TransportSession {
        connection: Arc::new(Connection { commands, session }),
        incoming: incoming_rx,
    })
}

/// Dispatches only when opening or switching a connection. Each spawned future has one fixed
/// observer type, so its ordinary poll path never dispatches between plain and monitored modes.
#[inline(never)]
fn run_writer<S: Sink<Message, Error = Error> + Unpin + Send + 'static>(
    sink: S,
    command_rx: mpsc::Receiver<Command>,
    session: Arc<Session>,
) {
    let mut writer_control = session.control.subscribe();
    let control = writer_control.borrow_and_update().clone();
    let (monitor, ready) = match control {
        Control::Stopped => return,
        Control::Plain => (None, None),
        Control::Observe { monitor, applied } => (monitor, applied.writer.lock().unwrap().take()),
    };
    match monitor {
        Some(monitor) => {
            tokio::spawn(writer_task(
                sink,
                command_rx,
                writer_control,
                session,
                monitor,
                ready,
            ));
        }
        None => {
            tokio::spawn(writer_task(
                sink,
                command_rx,
                writer_control,
                session,
                Plain,
                ready,
            ));
        }
    }
}

async fn writer_task<
    S: Sink<Message, Error = Error> + Unpin + Send + 'static,
    O: Observe + 'static,
>(
    mut sink: S,
    mut commands: mpsc::Receiver<Command>,
    mut control: watch::Receiver<Control>,
    session: Arc<Session>,
    observer: O,
    ready: Option<oneshot::Sender<()>>,
) {
    if let Some(ready) = ready {
        let _ = ready.send(());
    }
    write_loop(&mut sink, &mut commands, &mut control, &session, &observer).await;
    // No other task can use these socket resources until this task hands them over here.
    run_writer(sink, commands, session);
}

#[inline(never)]
fn run_reader<S: Stream<Item = Result<Message, Error>> + Unpin + Send + 'static>(
    stream: S,
    incoming: mpsc::Sender<Result<RelayMessage, TransportError>>,
    session: Arc<Session>,
    liveness: Liveness,
    pending_incoming: Option<RelayMessage>,
) {
    let mut reader_control = session.control.subscribe();
    let control = reader_control.borrow_and_update().clone();
    let (monitor, ready) = match control {
        Control::Stopped => return,
        Control::Plain => (None, None),
        Control::Observe { monitor, applied } => (monitor, applied.reader.lock().unwrap().take()),
    };
    match monitor {
        Some(monitor) => {
            tokio::spawn(reader_task(
                stream,
                incoming,
                reader_control,
                session,
                monitor,
                ready,
                liveness,
                pending_incoming,
            ));
        }
        None => {
            tokio::spawn(reader_task(
                stream,
                incoming,
                reader_control,
                session,
                Plain,
                ready,
                liveness,
                pending_incoming,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn reader_task<
    S: Stream<Item = Result<Message, Error>> + Unpin + Send + 'static,
    O: Observe + 'static,
>(
    mut stream: S,
    incoming: mpsc::Sender<Result<RelayMessage, TransportError>>,
    mut control: watch::Receiver<Control>,
    session: Arc<Session>,
    observer: O,
    ready: Option<oneshot::Sender<()>>,
    mut liveness: Liveness,
    mut pending_incoming: Option<RelayMessage>,
) {
    if let Some(ready) = ready {
        let _ = ready.send(());
    }
    read_loop(
        &mut stream,
        &incoming,
        &mut control,
        &session,
        &observer,
        &mut liveness,
        &mut pending_incoming,
    )
    .await;
    run_reader(stream, incoming, session, liveness, pending_incoming);
}

#[cfg(test)]
mod tests;
