//! What the Swift crossing benchmark calls: an `Event` handle, the same event as a UniFFI record,
//! and lists of each. Each call returns the same prebuilt value, so a call costs its crossing.

use std::sync::{Arc, LazyLock};

use fava_primitives::{Event, EventId, PublicKey, Tag, Tags, Timestamp};

mod feed_rig;

pub use fava;
pub use fava_feed;
pub use fava_primitives;

uniffi::setup_scaffolding!();

/// A 280-byte note with two tags.
static EVENT: LazyLock<Arc<Event>> = LazyLock::new(|| {
    let pubkey = PublicKey::from_byte_array([7; 32]);
    let created_at = Timestamp::from_secs(1_700_000_000);
    let tags = Tags::from_list(vec![
        Tag::hashtag("nostr"),
        Tag::event(EventId::from_byte_array([9; 32])),
    ]);
    let content = "x".repeat(280);
    Arc::new(Event {
        id: fava_primitives::compute_id(&pubkey, &created_at, 1, &tags, &content),
        pubkey,
        created_at,
        kind: 1,
        tags,
        content,
        sig: None,
    })
});

/// The event as a UniFFI record: every field of it is copied across, shown or not. The
/// benchmark's counterpart to the `Event` handle, which Swift reads one field at a time.
#[derive(Clone, uniffi::Record)]
pub struct EventRecord {
    pub id: String,
    pub pubkey: String,
    pub created_at: u64,
    pub kind: u16,
    pub tags: Vec<Vec<String>>,
    pub content: String,
    pub sig: Option<String>,
}

static RECORD: LazyLock<EventRecord> = LazyLock::new(|| EventRecord {
    id: EVENT.id.to_hex(),
    pubkey: EVENT.pubkey.to_hex(),
    created_at: EVENT.created_at.as_secs(),
    kind: EVENT.kind,
    tags: EVENT
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect(),
    content: EVENT.content.clone(),
    sig: EVENT.sig.map(|signature| signature.to_hex()),
});

#[fava_uniffi::export]
pub fn event_handle() -> Arc<Event> {
    EVENT.clone()
}

#[fava_uniffi::export]
pub fn event_handles(count: u32) -> Vec<Arc<Event>> {
    vec![EVENT.clone(); count as usize]
}

#[fava_uniffi::export]
pub fn event_record() -> EventRecord {
    RECORD.clone()
}

#[fava_uniffi::export]
pub fn event_records(count: u32) -> Vec<EventRecord> {
    vec![RECORD.clone(); count as usize]
}

#[fava_uniffi::export]
pub fn numbers(count: u32) -> Vec<u64> {
    (0..u64::from(count)).collect()
}

/// A number a `Ticker` publishes.
#[derive(uniffi::Object)]
pub struct Tick(u64);

#[fava_uniffi::export]
impl Tick {
    pub fn number(&self) -> u64 {
        self.0
    }
}

fava_uniffi::live!(
    /// The newest `Tick` of a `Ticker`.
    pub LiveTick, Tick
);

/// A value that changes when `tick` runs, for the wake and fan-out rows: one change reaching as
/// many listeners as Swift attaches.
#[derive(uniffi::Object)]
pub struct Ticker {
    value: fava_live::Value<Tick>,
}

#[fava_uniffi::export]
impl Ticker {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            value: fava_live::Value::new(Tick(0)),
        })
    }

    pub fn live(&self) -> Arc<LiveTick> {
        LiveTick::new(self.value.live())
    }

    /// Publishes the next number.
    pub fn tick(&self) {
        let next = self.value.snapshot().0 + 1;
        self.value
            .set(Tick(next))
            .expect("the ticker is open while it is held");
    }
}
