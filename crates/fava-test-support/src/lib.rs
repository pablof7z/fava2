use fava_event_model::Event;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, SecretKey, Timestamp};

/// Deterministic actor: the same name always yields the same keys (name up to 31 bytes).
pub fn actor(name: &str) -> Keys {
    let mut secret = [0u8; 32];
    secret[0] = 1;
    secret[1..=name.len()].copy_from_slice(name.as_bytes());
    Keys::new(SecretKey::from_slice(&secret).unwrap())
}

/// Signed kind-1 event at a fixed time.
pub fn note(by: &Keys, content: &str, created_at: u64) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(by)
        .unwrap()
        .into()
}
