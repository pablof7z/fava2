use std::sync::{Arc, Mutex, OnceLock};

use fava_primitives::RelayUrl;
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Traffic, TrafficCallback, TransportConnection,
    TransportError, TransportSession, decode, encode,
};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::{Error, Message};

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
            _ = control.changed() => return,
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
            },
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
) {
    loop {
        let item = tokio::select! {
            _ = control.changed() => return,
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    observer.received(text.as_str());
                    match decode(text.as_str()) {
                        Ok(Some(message)) => Some(Ok(message)),
                        Ok(None) | Err(_) => None,
                    }
                },
                Some(Ok(Message::Close(frame))) => Some(Err(TransportError::new(
                    frame.map(|frame| frame.reason.to_string()).unwrap_or_else(|| "WebSocket closed".into())
                ))),
                Some(Ok(_)) => None,
                Some(Err(error)) => Some(Err(TransportError::new(error.to_string()))),
                None => Some(Err(TransportError::new("WebSocket stream ended"))),
            },
        };
        let Some(item) = item else { continue };
        let terminal = item.is_err();
        if incoming.send(item).await.is_err() || terminal {
            session.stop();
            return;
        }
    }
}

pub(super) async fn open(relay: RelayUrl) -> Result<TransportSession, TransportError> {
    let (socket, _) = tokio_tungstenite::connect_async(relay.as_str())
        .await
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
    });

    run_writer(sink, command_rx, Arc::clone(&session));
    run_reader(stream, incoming, Arc::clone(&session));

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
            ));
        }
    }
}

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
) {
    if let Some(ready) = ready {
        let _ = ready.send(());
    }
    read_loop(&mut stream, &incoming, &mut control, &session, &observer).await;
    run_reader(stream, incoming, session);
}

#[cfg(test)]
mod tests;
