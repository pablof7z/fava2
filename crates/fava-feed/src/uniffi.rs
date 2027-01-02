//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! A `Feed` is an object. Its list reaches Swift as the feed's own steps: `listen` starts a task
//! that awaits [`FeedChanges::next`](crate::FeedChanges::next) and hands each batch to the app's
//! `FeedListener`, so Swift keeps a copy of the list by applying positions and never sorts,
//! deduplicates or searches. The whole list is not projected: it would cross every event per
//! change.

use std::sync::Arc;

use fava::SubscribeBuilder;
use fava_primitives::{Event, EventId, RelayUrl, Timestamp};
use fava_uniffi::Listening;

use crate::{Feed, FeedChange, RelayPaging, RelayStatus};

/// A feed source's current read and paging progress on one relay.
#[derive(Clone, uniffi::Record)]
struct FeedRelayPaging {
    subscription: u64,
    relay: RelayUrl,
    head_answered: bool,
    pages: u64,
    cursor: Option<Timestamp>,
    status: RelayStatus,
}

impl From<&RelayPaging> for FeedRelayPaging {
    fn from(row: &RelayPaging) -> Self {
        Self {
            subscription: row.subscription as u64,
            relay: row.relay.clone(),
            head_answered: row.head_answered,
            pages: row.pages as u64,
            cursor: row.cursor,
            status: row.status.clone(),
        }
    }
}

fava_uniffi::live!(
    /// One progress row per source and relay, independent of how many events the feed holds.
    LiveFeedRelays, clone Vec<FeedRelayPaging>
);

/// An event at a position of the list, with its id read once by Rust.
#[derive(uniffi::Record)]
struct PlacedEvent {
    /// The position in the list after the step.
    index: u64,
    id: EventId,
    /// The event's `created_at`, read once by Rust.
    created_at: Timestamp,
    event: Arc<Event>,
}

impl PlacedEvent {
    fn of((position, event): &(usize, Arc<Event>)) -> Self {
        Self {
            index: *position as u64,
            id: event.id,
            created_at: event.created_at,
            event: Arc::clone(event),
        }
    }
}

/// One step of the feed's list, in positions of the newest-first list (`FeedChange`).
///
/// Applied in this order to the list before the step, it gives the list after it: remove each
/// position of `removed`, insert each of `inserted` at its position, replace each of `updated`
/// at its position.
#[derive(uniffi::Record)]
#[uniffi(name = "FeedChange")]
struct FeedStep {
    /// Positions in the list before the step whose event left, highest first.
    removed: Vec<u64>,
    /// Positions in the list after the step whose event joined, lowest first.
    inserted: Vec<PlacedEvent>,
    /// Positions in the list after the step whose event was replaced by its same-id upgrade.
    updated: Vec<PlacedEvent>,
}

impl From<&FeedChange> for FeedStep {
    fn from(change: &FeedChange) -> Self {
        Self {
            removed: change
                .removed
                .iter()
                .map(|position| *position as u64)
                .collect(),
            inserted: change.inserted.iter().map(PlacedEvent::of).collect(),
            updated: change.updated.iter().map(PlacedEvent::of).collect(),
        }
    }
}

/// Receives the feed's steps (`Feed.listen`): every step since the last call, in order, the
/// first call holding the whole list as insertions. The next call waits for this one to return.
#[uniffi::export(with_foreign)]
#[async_trait::async_trait]
trait FeedListener: Send + Sync {
    async fn changed(&self, steps: Vec<FeedStep>);
}

#[fava_uniffi::export]
impl Feed {
    /// Starts the described subscriptions as the feed's own.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(subscriptions: Vec<Arc<SubscribeBuilder>>) -> Arc<Self> {
        Arc::new(Self::new(
            subscriptions
                .iter()
                .map(|builder| SubscribeBuilder::clone(builder)),
        ))
    }

    /// Asks for up to `count` events older than what each source shows.
    #[uniffi::method(name = "loadOlder")]
    fn uniffi_load_older(&self, count: u64) {
        self.load_older(count as usize);
    }

    /// Live read and paging progress for every source and selected relay.
    #[uniffi::method(name = "relays")]
    fn uniffi_relays(&self) -> Arc<LiveFeedRelays> {
        LiveFeedRelays::new(
            self.relays()
                .map(|rows| rows.iter().map(Into::into).collect()),
        )
    }

    /// The call a view makes when a row appears: `createdAt` is the row's, `pageSize` the count of
    /// the page it may ask for. Rust decides whether the row reaches the boundary and pages.
    #[uniffi::method(name = "rowAppeared")]
    fn uniffi_row_appeared(&self, created_at: Timestamp, page_size: u64) {
        self.row_appeared(created_at, page_size as usize);
    }

    /// Hands `listener` the feed's steps until the returned `Listening` drops, which also
    /// releases the feed's hold on its subscriptions if nothing else keeps it. The queue is taken
    /// before this returns, so the listener's first call holds the whole list however soon Swift
    /// reads.
    #[uniffi::method(name = "listen")]
    fn uniffi_listen(&self, listener: Arc<dyn FeedListener>) -> Arc<Listening> {
        let mut changes = self.changes();
        fava_uniffi::listening(async move {
            loop {
                let steps: Vec<FeedStep> =
                    changes.next().await.iter().map(FeedStep::from).collect();
                listener.changed(steps).await;
            }
        })
    }
}

#[cfg(test)]
mod tests;
