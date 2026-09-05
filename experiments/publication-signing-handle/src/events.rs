use std::sync::{Arc, Mutex};

use crate::types::{Event, EventId};

/// Result of accepting an event.
#[derive(Debug, Clone)]
pub enum AcceptResult {
    Accepted(EventId),
    Refused(String),
    Failed(String),
}

/// A level counter that advances each time Events state changes.
/// Subscriptions watch this to know when to re-derive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventsLevel(pub u64);

struct Inner {
    accepted: Vec<Event>,
    level: EventsLevel,
    /// Optional hook invoked synchronously, just *after* the store write but
    /// *before* returning from accept(). Used by S-3 tests to prove
    /// commit-before-effect ordering.
    accept_hook: Option<Arc<dyn Fn(EventId) + Send + Sync>>,
}

/// Accepts events and tracks them. Subscriptions derive from this.
#[derive(Clone)]
pub struct Events {
    inner: Arc<Mutex<Inner>>,
    level_tx: Arc<tokio::sync::watch::Sender<EventsLevel>>,
    pub level_rx: tokio::sync::watch::Receiver<EventsLevel>,
}

impl Events {
    pub fn new() -> Self {
        let (level_tx, level_rx) = tokio::sync::watch::channel(EventsLevel(0));
        Self {
            inner: Arc::new(Mutex::new(Inner {
                accepted: Vec::new(),
                level: EventsLevel(0),
                accept_hook: None,
            })),
            level_tx: Arc::new(level_tx),
            level_rx,
        }
    }

    /// Install a hook called after each accepted event (with its EventId).
    /// Used by S-3 tests to verify commit-before-effect ordering.
    pub fn set_accept_hook(&self, hook: impl Fn(EventId) + Send + Sync + 'static) {
        self.inner.lock().unwrap().accept_hook = Some(Arc::new(hook));
    }

    /// Accept a signed event. Returns `Accepted(id)` on success.
    /// Increments the level counter and notifies watchers.
    pub fn accept(&self, event: Event) -> AcceptResult {
        let event_id = event.id;
        let hook = {
            let mut inner = self.inner.lock().unwrap();
            inner.accepted.push(event);
            inner.level.0 += 1;
            let new_level = inner.level;
            let hook = inner.accept_hook.clone();
            drop(inner);
            let _ = self.level_tx.send(new_level);
            hook
        };
        if let Some(hook) = hook {
            hook(event_id);
        }
        AcceptResult::Accepted(event_id)
    }

    /// All accepted events.
    pub fn all(&self) -> Vec<Event> {
        self.inner.lock().unwrap().accepted.clone()
    }

    /// Current level.
    pub fn current_level(&self) -> EventsLevel {
        self.inner.lock().unwrap().level
    }
}
