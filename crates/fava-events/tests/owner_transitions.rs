mod owner_transition_errors;
mod owner_transition_policy;

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, mpsc},
    task::{Context, Wake, Waker},
    time::Duration,
};

use fava_event_store_memory::MemoryEventStore;
use fava_events::Events;
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind};

const BOUND: Duration = Duration::from_secs(2);

struct Reenter {
    progress: mpsc::Sender<&'static str>,
    call: Box<dyn Fn() + Send + Sync>,
}

impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.progress.send("callback entered").unwrap();
        (self.call)();
        self.progress.send("callback returned").unwrap();
    }
}

fn arm<F: Future>(
    future: Pin<&mut F>,
    progress: mpsc::Sender<&'static str>,
    call: impl Fn() + Send + Sync + 'static,
) {
    let waker = Waker::from(Arc::new(Reenter {
        progress,
        call: Box::new(call),
    }));
    assert!(future.poll(&mut Context::from_waker(&waker)).is_pending());
}

fn assert_reentry_returns(run: impl FnOnce(mpsc::Sender<&'static str>) + Send + 'static) {
    let (progress_tx, progress_rx) = mpsc::channel();
    std::thread::spawn(move || run(progress_tx));

    assert_eq!(progress_rx.recv_timeout(BOUND), Ok("callback entered"));
    assert_eq!(
        progress_rx.recv_timeout(BOUND),
        Ok("callback returned"),
        "synchronous observer callback did not return after reentering its owner"
    );
    assert_eq!(
        progress_rx.recv_timeout(BOUND),
        Ok("outer transition returned"),
        "outer owner transition did not return after observer reentry"
    );
}

fn signed(content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .finalize(&Keys::generate())
        .unwrap()
}

#[test]
fn events_observer_can_reenter_events() {
    assert_reentry_returns(|progress| {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let event = signed("events observer reentry");
        let reentrant = events.clone();
        let repeated = event.clone();
        let mut changes = events.subscribe_changes();
        let mut changed = std::pin::pin!(changes.changed());
        arm(changed.as_mut(), progress.clone(), move || {
            reentrant.accept(repeated.clone(), None).unwrap();
        });

        events.accept(event, None).unwrap();
        progress.send("outer transition returned").unwrap();
    });
}
