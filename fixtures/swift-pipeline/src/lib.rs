//! The native library of the Swift pipeline test: the projected crates under test, and a source
//! of events to wake a live value with.

use std::sync::Arc;
use std::time::Duration;

use fava_live::Value;
use fava_primitives::{Event, PublicKey, Tag, Tags, Timestamp};

pub use fava_nip19;
pub use fava_primitives;

uniffi::setup_scaffolding!();

fava_uniffi::live!(
    /// The newest event a `Source` published.
    pub LiveEvent, Event
);

fn event(content: &str) -> Event {
    let pubkey = PublicKey::from_byte_array([7; 32]);
    let created_at = Timestamp::from_secs(1_700_000_000);
    let tags = Tags::from_list(vec![
        Tag::hashtag("nostr"),
        Tag::event(fava_primitives::EventId::from_byte_array([9; 32])),
    ]);
    Event {
        id: fava_primitives::compute_id(&pubkey, &created_at, 1, &tags, content),
        pubkey,
        created_at,
        kind: 1,
        tags,
        content: content.to_owned(),
        sig: None,
    }
}

/// An event that changes when `publish` runs.
#[derive(uniffi::Object)]
pub struct Source {
    value: Value<Event>,
}

#[fava_uniffi::export]
impl Source {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            value: Value::new(event("first")),
        })
    }

    pub fn live(&self) -> Arc<LiveEvent> {
        LiveEvent::new(self.value.live())
    }

    pub fn publish(&self, content: String) {
        self.value
            .set(event(&content))
            .expect("the source is open while it is held");
    }
}

#[fava_uniffi::export]
pub fn sample_event() -> Arc<Event> {
    Arc::new(event("hello"))
}

/// Spawns a task, which only works with the runtime entered.
#[fava_uniffi::export]
pub fn spawn_in_runtime() -> u64 {
    let (sender, receiver) = std::sync::mpsc::channel();
    tokio::spawn(async move {
        sender.send(42).expect("the receiver waits");
    });
    receiver.recv().expect("the task sends")
}

/// Sleeps on the runtime's timer, which only works with the runtime entered.
#[fava_uniffi::export]
pub async fn sleep_then(milliseconds: u64, text: String) -> String {
    tokio::time::sleep(Duration::from_millis(milliseconds)).await;
    text
}
