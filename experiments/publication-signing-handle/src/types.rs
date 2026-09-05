use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicationId(u64);

impl PublicationId {
    pub fn new() -> Self {
        Self(next_id())
    }
}

impl std::fmt::Display for PublicationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pub-{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventId(u64);

impl EventId {
    pub fn new() -> Self {
        Self(next_id())
    }
}

impl std::fmt::Display for EventId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "event-{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicKey(u64);

impl PublicKey {
    pub fn new() -> Self {
        Self(next_id())
    }
}

impl std::fmt::Display for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pk-{}", self.0)
    }
}

/// A builder for an unsigned event.
#[derive(Debug, Clone)]
pub struct EventBuilder {
    pub author: PublicKey,
    pub content: String,
}

impl EventBuilder {
    pub fn new(author: PublicKey, content: impl Into<String>) -> Self {
        Self {
            author,
            content: content.into(),
        }
    }
}

/// A fully signed event ready for acceptance by Events.
#[derive(Debug, Clone)]
pub struct Event {
    pub id: EventId,
    pub author: PublicKey,
    pub content: String,
}

impl Event {
    pub fn from_builder(builder: &EventBuilder) -> Self {
        Self {
            id: EventId::new(),
            author: builder.author,
            content: builder.content.clone(),
        }
    }
}

/// The set of relay destinations for a publication.
#[derive(Debug, Clone)]
pub enum WriteRelays {
    /// Explicit destination set. `To(vec![])` makes the publication terminal
    /// on accepted materialization without synthetic delivery outcomes.
    To(Vec<String>),
}
