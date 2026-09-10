//! Public completion witnesses, including held external futures and destructors.

use super::*;
use channel_transport::ChannelTransport;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys};

struct Accept;
impl EventAcceptor for Accept {
    fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
        Box::pin(async { EventAcceptance::Accepted })
    }
}

fn relay() -> RelayUrl {
    "wss://shutdown.example".parse().unwrap()
}
fn event() -> Event {
    EventBuilder::new(Kind::TextNote, "completion witness")
        .finalize(&Keys::generate())
        .unwrap()
}

struct CloseGateTransport {
    inner: Arc<ChannelTransport>,
    closing: mpsc::Sender<()>,
    permit: Mutex<Option<oneshot::Receiver<()>>>,
    destroyed: Mutex<Option<oneshot::Sender<()>>>,
}

struct CloseGateWriter {
    inner: Arc<dyn TransportWriter>,
    closing: mpsc::Sender<()>,
    permit: Mutex<Option<oneshot::Receiver<()>>>,
    destroyed: Mutex<Option<oneshot::Sender<()>>>,
}

impl Drop for CloseGateWriter {
    fn drop(&mut self) {
        if let Some(destroyed) = self.destroyed.get_mut().unwrap().take() {
            let _ = destroyed.send(());
        }
    }
}

impl TransportWriter for CloseGateWriter {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        self.inner.write(frame)
    }
    fn close(&self) -> BoxFuture<()> {
        let close = self.inner.close();
        let closing = self.closing.clone();
        let permit = self.permit.lock().unwrap().take();
        Box::pin(async move {
            close.await;
            if let Some(permit) = permit {
                closing.send(()).await.unwrap();
                permit.await.unwrap();
            }
        })
    }
}

impl Transport for CloseGateTransport {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let connect = self.inner.connect(relay);
        let closing = self.closing.clone();
        let permit = self.permit.lock().unwrap().take();
        let destroyed = self.destroyed.lock().unwrap().take();
        Box::pin(async move {
            let session = connect.await?;
            Ok(TransportSession {
                writer: Arc::new(CloseGateWriter {
                    inner: session.writer,
                    closing,
                    permit: Mutex::new(permit),
                    destroyed: Mutex::new(destroyed),
                }),
                incoming: session.incoming,
            })
        })
    }
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<DocumentResult, TransportError>> {
        self.inner.document(relay)
    }
}

#[tokio::test]
async fn shutdown_waits_for_session_destructor_and_releases_dependencies_with_final_views_retained()
{
    tokio::time::timeout(Duration::from_secs(3), async {
        let (inner, mut fixture) = ChannelTransport::new();
        let (closing, mut close_started) = mpsc::channel(1);
        let (finish_close, permit) = oneshot::channel();
        let (destroyed, mut writer_destroyed) = oneshot::channel();
        let transport = Arc::new(CloseGateTransport {
            inner,
            closing,
            permit: Mutex::new(Some(permit)),
            destroyed: Mutex::new(Some(destroyed)),
        });
        let weak_transport = Arc::downgrade(&transport);
        let accept = Arc::new(Accept);
        let weak_accept = Arc::downgrade(&accept);
        let relays = Relays::new(transport, accept);
        let read = relays.read(relay(), [Filter::new()]);
        let read_view = read.live();
        let send = relays.send(relay(), event());
        let document = relays.document(relay());
        let mut pending_document = fixture.documents.recv().await.unwrap();
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let mut first_write = connection.writes.recv().await.unwrap();
        let mut second_write = connection.writes.recv().await.unwrap();
        let completion = relays.shutdown();
        assert!(relays.is_shutdown());
        let refused_read = relays.read(relay(), [Filter::new()]);
        let refused_send = relays.send(relay(), event());
        let refused_document = relays.document(relay());
        assert_eq!(
            refused_read.snapshot().phase,
            RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
        );
        assert_eq!(
            refused_send.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::OwnerShutdown)
        );
        assert!(refused_document.live().is_closed());
        // The completion future itself is owned and does not retain Relays or
        // its dependencies. Only the still-running tasks keep them alive now.
        drop(relays);
        close_started.recv().await.unwrap();
        assert!(weak_transport.upgrade().is_some());
        assert!(writer_destroyed.try_recv().is_err());
        tokio::pin!(completion);
        tokio::select! {
            biased;
            _ = &mut completion => panic!("completion preceded held transport cleanup"),
            _ = std::future::ready(()) => {},
        }
        finish_close.send(()).unwrap();
        completion.await;
        assert_eq!(writer_destroyed.try_recv(), Ok(()));
        assert!(
            weak_transport.upgrade().is_none(),
            "completed tasks retained transport"
        );
        assert!(
            weak_accept.upgrade().is_none(),
            "completed tasks retained Events adapter"
        );
        first_write.cancelled().await;
        second_write.cancelled().await;
        pending_document.cancelled().await;
        assert!(read_view.is_closed());
        assert!(send.live().is_closed());
        assert!(document.live().is_closed());
        assert_eq!(
            read.snapshot().phase,
            RelayReadPhase::Ended(RelayReadEnd::OwnerShutdown)
        );
        assert_eq!(
            send.snapshot().phase,
            RelaySendPhase::Ended(RelaySendEnd::OwnerShutdown)
        );
        assert!(fixture.connects.try_recv().is_err());
        assert!(fixture.documents.try_recv().is_err());
    })
    .await
    .expect("shutdown did not complete owned resource destruction");
}

#[tokio::test]
async fn unpolled_shutdown_stops_admission_and_cancels_connect_before_completion_is_awaited() {
    tokio::time::timeout(Duration::from_secs(2), async {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let read = relays.read(relay(), [Filter::new()]);
        let mut connect = fixture.connects.recv().await.unwrap();
        let completion = relays.shutdown();
        let after = relays.read(relay(), [Filter::new()]);
        assert!(after.live().is_closed());
        connect.cancelled().await;
        assert!(fixture.connects.try_recv().is_err());
        completion.await;
        assert!(read.live().is_closed());
        relays.shutdown().await;
    })
    .await
    .expect("unpolled shutdown failed synchronous withdrawal");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_admission_cannot_register_work_after_shutdown_completion() {
    tokio::time::timeout(Duration::from_secs(3), async {
        for _ in 0..16 {
            let (transport, mut fixture) = ChannelTransport::new();
            let weak = Arc::downgrade(&transport);
            let relays = Relays::new(transport, Arc::new(Accept));
            let barrier = Arc::new(tokio::sync::Barrier::new(2));
            let admitting = relays.clone();
            let join = Arc::clone(&barrier);
            let admission = tokio::spawn(async move {
                join.wait().await;
                admitting.read(relay(), [Filter::new()])
            });
            barrier.wait().await;
            relays.shutdown().await;
            let read = admission.await.unwrap();
            drop(relays);
            assert!(read.live().is_closed());
            assert!(weak.upgrade().is_none());
            while let Ok(mut connect) = fixture.connects.try_recv() {
                connect.cancelled().await;
            }
        }
    })
    .await
    .expect("admission raced task-tracker closure");
}
