//! Counts and sends: queuing them, starting their reply clocks and expiring
//! them when the relay does not answer.

use tokio::sync::oneshot;
use tokio::time::Instant;

use nostr::prelude::{Event, Filter};

use super::{
    Conn, Count, CountOp, Id, REPLY_TIMEOUT, SendOp, Sent, Shared, State, count_id, parse_sub,
};
use crate::wire::OutboundFrame;

impl Shared {
    pub(super) fn add_count(
        &self,
        filters: Vec<Filter>,
        answer: oneshot::Sender<Result<Count, String>>,
    ) -> u64 {
        let mut state = self.lock();
        let id = state.id();
        if self.is_shutdown() {
            let _ = answer.send(Err("fava shut down".into()));
            return id;
        }
        state.main().queue(OutboundFrame::Count {
            subscription_id: count_id(id),
            filters: filters.clone(),
        });
        state.counts.insert(
            id,
            CountOp {
                filters,
                deadline: None,
                awaiting_auth: None,
                answer: Some(answer),
            },
        );
        id
    }

    pub(super) fn add_send(&self, event: Event, answer: oneshot::Sender<Sent>) -> u64 {
        let mut state = self.lock();
        let id = state.id();
        if self.is_shutdown() {
            return id;
        }
        state.main().queue(OutboundFrame::Event {
            event: event.clone(),
        });
        state.sends.insert(
            id,
            SendOp {
                conn: Conn::Main,
                event,
                deadline: None,
                awaiting_auth: None,
                answer: Some(answer),
            },
        );
        id
    }

    /// Starts the reply clock of what was just written.
    pub(super) fn written(&self, conn: Conn, frame: &OutboundFrame) {
        let deadline = Instant::now() + REPLY_TIMEOUT;
        let mut state = self.lock();
        match frame {
            OutboundFrame::Event { event } => {
                for send in state.sends.values_mut() {
                    if send.conn == conn && send.event.id == event.id {
                        send.deadline = Some(deadline);
                    }
                }
            }
            OutboundFrame::Count {
                subscription_id, ..
            } => {
                if let Some(Id::Count(id)) = parse_sub(subscription_id)
                    && let Some(count) = state.counts.get_mut(&id)
                {
                    count.deadline = Some(deadline);
                }
            }
            _ => {}
        }
    }

    pub(super) fn next_deadline(&self, conn: Conn) -> Option<Instant> {
        let state = self.lock();
        let sends = state
            .sends
            .values()
            .filter(|send| send.conn == conn)
            .filter_map(|send| send.deadline);
        let counts = state
            .counts
            .values()
            .filter(|_| conn == Conn::Main)
            .filter_map(|count| count.deadline);
        sends.chain(counts).min()
    }

    /// No answer in time: write an event again; give up on a count.
    pub(super) fn expire(&self, conn: Conn) {
        let now = Instant::now();
        let mut state = self.lock();
        let State {
            sends,
            counts,
            conns,
            ..
        } = &mut *state;
        let Some(current) = conns.get_mut(&conn) else {
            return;
        };
        for send in sends.values_mut().filter(|send| send.conn == conn) {
            if send.deadline.is_some_and(|deadline| deadline <= now) {
                send.deadline = None;
                current.queue(OutboundFrame::Event {
                    event: send.event.clone(),
                });
            }
        }
        if conn == Conn::Main {
            let expired: Vec<u64> = counts
                .iter()
                .filter(|(_, count)| count.deadline.is_some_and(|deadline| deadline <= now))
                .map(|(id, _)| *id)
                .collect();
            for id in expired {
                if let Some(answer) = counts.remove(&id).and_then(|count| count.answer) {
                    let _ = answer.send(Err("no answer".into()));
                }
            }
        }
    }
}
