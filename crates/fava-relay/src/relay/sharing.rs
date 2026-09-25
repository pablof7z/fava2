//! REQ sharing: readers attach to the relay subscriptions that cover their
//! filters, pending subscriptions are written once the debounce passes, and
//! each subscription's pipeline stores its events in order.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_live::{Notification, Value};
use nostr::prelude::Filter;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::cover::{Cover, absorb, covers, subtract};
use super::{
    Conn, MAX_BATCH, PipelineItem, REQ_DEBOUNCE, ReqPhase, ReqState, Reader, Shared, State,
    Subscription, sub_id,
};
use crate::wire::OutboundFrame;

/// The state a reader holding these relay subscriptions is in now, from the
/// weakest of its held relay subscriptions: `Pending` if any is not written
/// on the relay's current connection, else `Active`, with `eosed` set only
/// once every one of them has sent `EOSE`.
fn reader_state(
    subscriptions: &BTreeMap<u64, Subscription>,
    main_ready: bool,
    holds: &BTreeSet<u64>,
) -> ReqState {
    if !main_ready || holds.iter().any(|id| subscriptions[id].pipeline.is_none()) {
        return ReqState::new(ReqPhase::Pending);
    }
    ReqState {
        phase: ReqPhase::Active,
        eosed: holds.iter().all(|id| subscriptions[id].eosed),
    }
}

impl Shared {
    fn open_subscription(&self, state: &mut State, filters: Vec<Filter>) -> u64 {
        let id = state.id();
        state.subscriptions.insert(
            id,
            Subscription {
                filters,
                readers: BTreeSet::new(),
                eosed: false,
                awaiting_auth: None,
                pipeline: None,
            },
        );
        if state.flush_at.is_none() {
            state.flush_at = Some(Instant::now() + REQ_DEBOUNCE);
        }
        state.main().wake.notify_one();
        id
    }

    /// Attaches a reader to every relay subscription covering its filters and
    /// leaves only the uncovered parts pending. Returns the reader's id and
    /// its state value, already closed for a REQ made on a shut-down relay.
    pub(super) fn add_reader(self: &Arc<Self>, filters: Vec<Filter>) -> (u64, Value<ReqState>) {
        let mut state = self.lock();
        let id = state.id();
        if self.is_shutdown() {
            let value = Value::new(ReqState::new(ReqPhase::Pending));
            value.close();
            return (id, value);
        }
        let empty_req = filters.is_empty();
        let mut holds = BTreeSet::new();
        for mut remaining in filters {
            let subscriptions: Vec<(u64, Vec<Filter>)> = state
                .subscriptions
                .iter()
                .map(|(id, subscription)| (*id, subscription.filters.clone()))
                .collect();
            let mut complete = false;
            'subscriptions: for (subscription, open_filters) in subscriptions {
                for open_filter in open_filters {
                    match covers(&open_filter, &remaining) {
                        Cover::All => {
                            holds.insert(subscription);
                            complete = true;
                            break 'subscriptions;
                        }
                        Cover::Values(values) => {
                            holds.insert(subscription);
                            if subtract(&mut remaining, &values) {
                                complete = true;
                                break 'subscriptions;
                            }
                        }
                        Cover::Nothing => {}
                    }
                }
            }
            if complete {
                continue;
            }

            let pending: Vec<(u64, usize)> = state
                .subscriptions
                .iter()
                .filter(|(_, subscription)| subscription.pipeline.is_none())
                .flat_map(|(id, subscription)| {
                    (0..subscription.filters.len()).map(move |filter| (*id, filter))
                })
                .collect();
            let mut absorbed = None;
            for (subscription, filter) in pending {
                if absorb(
                    &mut state
                        .subscriptions
                        .get_mut(&subscription)
                        .expect("pending subscription")
                        .filters[filter],
                    &remaining,
                ) {
                    absorbed = Some(subscription);
                    break;
                }
            }
            if let Some(subscription) = absorbed {
                holds.insert(subscription);
            } else {
                holds.insert(self.open_subscription(&mut state, vec![remaining]));
            }
        }
        if empty_req {
            holds.insert(self.open_subscription(&mut state, Vec::new()));
        }
        for subscription in &holds {
            state
                .subscriptions
                .get_mut(subscription)
                .expect("attached subscription")
                .readers
                .insert(id);
        }
        let main_ready = state.main().ready;
        let computed = reader_state(&state.subscriptions, main_ready, &holds);
        let value = Value::new(computed);
        state.readers.insert(
            id,
            Reader {
                holds,
                state: value.clone(),
            },
        );
        (id, value)
    }

    pub(super) fn remove_reader(&self, reader: u64) {
        let mut state = self.lock();
        let Some(reader_state) = state.readers.remove(&reader) else {
            return;
        };
        reader_state.state.close();
        for subscription in reader_state.holds {
            Self::detach(&mut state, subscription, reader);
        }
    }

    /// Releases one reference, closing only a sent subscription's last one.
    fn detach(state: &mut State, subscription: u64, reader: u64) {
        let unread = state
            .subscriptions
            .get_mut(&subscription)
            .is_some_and(|open| {
                open.readers.remove(&reader);
                open.readers.is_empty()
            });
        if unread {
            let sent = state
                .subscriptions
                .remove(&subscription)
                .is_some_and(|subscription| subscription.pipeline.is_some());
            if sent {
                state.main().queue(OutboundFrame::Close {
                    subscription_id: sub_id(subscription),
                });
            } else if !state
                .subscriptions
                .values()
                .any(|subscription| subscription.pipeline.is_none())
            {
                state.flush_at = None;
            }
        }
    }

    fn eose(&self, subscription: u64, attempt: u64) {
        let mut state = self.lock();
        if !state
            .conns
            .get(&Conn::Main)
            .is_some_and(|conn| conn.ready && conn.attempt == attempt)
        {
            return;
        }
        let Some(open) = state.subscriptions.get_mut(&subscription) else {
            return;
        };
        open.eosed = true;
        let readers: Vec<u64> = open.readers.iter().copied().collect();
        let dispatch: Vec<_> = readers
            .into_iter()
            .filter_map(|id| Self::recompute(&mut state, true, id))
            .collect();
        drop(state);
        for notification in dispatch {
            notification.notify();
        }
    }

    /// Recomputes one reader's state against `main_ready`, publishing it
    /// under the lock and returning the notification to dispatch once the
    /// lock is released. `None` if the reader is gone or its state did not
    /// change.
    fn recompute(state: &mut State, main_ready: bool, id: u64) -> Option<Notification<ReqState>> {
        let State {
            readers,
            subscriptions,
            ..
        } = state;
        let reader = readers.get(&id)?;
        let computed = reader_state(subscriptions, main_ready, &reader.holds);
        if *reader.state.snapshot() == computed {
            return None;
        }
        reader.state.replace(computed).ok()
    }

    /// The relay closed a subscription: its readers become terminal. Returns
    /// each reader's value and its change notification so the caller can
    /// publish `Closed`, notify, and close it after releasing the state lock.
    pub(super) fn close_subscription(
        state: &mut State,
        subscription: u64,
        message: &str,
    ) -> Vec<(Value<ReqState>, Notification<ReqState>)> {
        let Some(closed) = state.subscriptions.remove(&subscription) else {
            return Vec::new();
        };
        let mut ended = Vec::new();
        for id in closed.readers {
            let Some(reader) = state.readers.remove(&id) else {
                continue;
            };
            if let Ok(notification) = reader
                .state
                .replace(ReqState::new(ReqPhase::Closed(message.to_owned())))
            {
                ended.push((reader.state.clone(), notification));
            }
            for other in reader.holds {
                if other != subscription {
                    Self::detach(state, other, id);
                }
            }
        }
        ended
    }

    fn closed(&self, subscription: u64, attempt: u64, message: String) {
        let mut state = self.lock();
        if !state
            .conns
            .get(&Conn::Main)
            .is_some_and(|conn| conn.ready && conn.attempt == attempt)
        {
            return;
        }
        let ended = Self::close_subscription(&mut state, subscription, &message);
        drop(state);
        for (value, notification) in ended {
            notification.notify();
            value.close();
        }
    }

    /// Recomputes and republishes every reader's state against the main
    /// connection's current readiness. Used where connecting or
    /// disconnecting changes the fact every REQ's state depends on.
    pub(super) fn republish_all(&self) {
        let mut state = self.lock();
        let main_ready = state.main().ready;
        let ids: Vec<u64> = state.readers.keys().copied().collect();
        let dispatch: Vec<_> = ids
            .into_iter()
            .filter_map(|id| Self::recompute(&mut state, main_ready, id))
            .collect();
        drop(state);
        for notification in dispatch {
            notification.notify();
        }
    }

    /// Writes every pending subscription once the relay's deadline passes.
    pub(super) fn flush(self: &Arc<Self>) {
        let mut state = self.lock();
        if !state.main().ready {
            return;
        }
        let pending: Vec<(u64, Vec<Filter>)> = state
            .subscriptions
            .iter()
            .filter(|(_, subscription)| subscription.pipeline.is_none())
            .map(|(id, subscription)| (*id, subscription.filters.clone()))
            .collect();
        let mut readers = BTreeSet::new();
        for (id, filters) in pending {
            let (pipeline, items) = mpsc::unbounded_channel();
            if !self.is_shutdown() {
                self.tasks.spawn(run_pipeline(Arc::clone(self), id, items));
            }
            let subscription = state
                .subscriptions
                .get_mut(&id)
                .expect("pending subscription");
            subscription.pipeline = Some(pipeline);
            readers.extend(subscription.readers.iter().copied());
            state.main().queue(OutboundFrame::Req {
                subscription_id: sub_id(id),
                filters,
            });
        }
        state.flush_at = None;
        let dispatch: Vec<_> = readers
            .into_iter()
            .filter_map(|id| Self::recompute(&mut state, true, id))
            .collect();
        drop(state);
        for notification in dispatch {
            notification.notify();
        }
    }
}

/// Stores each event, and handles `EOSE` or `CLOSED` only after the events
/// before it.
async fn run_pipeline(
    shared: Arc<Shared>,
    subscription: u64,
    mut items: mpsc::UnboundedReceiver<(u64, PipelineItem)>,
) {
    let mut pending = None;
    loop {
        let next = match pending.take() {
            Some(item) => Some(item),
            None => items.recv().await,
        };
        let Some((attempt, item)) = next else {
            break;
        };
        match item {
            PipelineItem::Event(event) => {
                let mut events = vec![event];
                while events.len() < MAX_BATCH {
                    match items.try_recv() {
                        Ok((_, PipelineItem::Event(event))) => {
                            events.push(event);
                        }
                        Ok(reply) => {
                            pending = Some(reply);
                            break;
                        }
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => break,
                    }
                }
                shared.accept(events).await;
            }
            PipelineItem::Eose => shared.eose(subscription, attempt),
            PipelineItem::Closed(message) => shared.closed(subscription, attempt, message),
        }
    }
}
