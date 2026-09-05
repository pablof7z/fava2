use std::sync::Arc;
use tokio::sync::watch;

use crate::{
    events::{Events, EventsLevel},
    publications::Publications,
    types::EventId,
};

/// A snapshot of subscription-relevant derived state.
#[derive(Debug, Clone)]
pub struct SubscriptionState {
    /// IDs of events that are accepted and ready.
    pub accepted_event_ids: Vec<EventId>,
    /// Number of publications currently awaiting signature or signing.
    pub pending_publications: usize,
    /// The Events level this was derived from.
    pub events_level: EventsLevel,
    /// The Publications level version this was derived from.
    pub publications_level: u64,
}

/// Re-derives its output on both Publications-level changes and Events-level
/// changes (dual-level derivation, S-8).
pub struct Subscriptions {
    events: Events,
    events_rx: watch::Receiver<EventsLevel>,
    publications: Arc<Publications>,
    publications_level_rx: watch::Receiver<u64>,
    subs_tx: watch::Sender<SubscriptionState>,
    pub subs_rx: watch::Receiver<SubscriptionState>,
}

impl Subscriptions {
    pub fn new(events: Events, publications: Arc<Publications>) -> Self {
        let events_rx = events.level_rx.clone();
        let publications_level_rx = publications.level_rx();

        let initial = Self::derive(&events, &publications);
        let (subs_tx, subs_rx) = watch::channel(initial);

        Self {
            events,
            events_rx,
            publications,
            publications_level_rx,
            subs_tx,
            subs_rx,
        }
    }

    fn derive(events: &Events, publications: &Publications) -> SubscriptionState {
        let accepted = events.all();
        let events_level = events.current_level();
        let publications_level = *publications.level_rx().borrow();

        // Count pending publications by scanning the level_rx borrow — we
        // can't iterate Publications records directly from here (they're
        // private). Instead, Subscriptions receives the Publications reference
        // and calls its public API. For simplicity in this experiment, we
        // expose a pending_count() method on Publications.
        let pending = publications.pending_count();

        SubscriptionState {
            accepted_event_ids: accepted.iter().map(|e| e.id).collect(),
            pending_publications: pending,
            events_level,
            publications_level,
        }
    }

    /// Run the subscription re-derivation loop. Call this in a spawned task.
    pub async fn run(mut self) {
        loop {
            tokio::select! {
                result = self.events_rx.changed() => {
                    if result.is_err() { break; }
                    let state = Self::derive(&self.events, &self.publications);
                    let _ = self.subs_tx.send(state);
                }
                result = self.publications_level_rx.changed() => {
                    if result.is_err() { break; }
                    let state = Self::derive(&self.events, &self.publications);
                    let _ = self.subs_tx.send(state);
                }
            }
        }
    }
}

// We need Publications to expose pending_count for Subscriptions to use.
// Add it to publications.rs via a separate impl here is not possible;
// we'll add it in publications.rs directly.
