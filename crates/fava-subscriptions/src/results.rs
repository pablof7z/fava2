//! What a subscription yields and reads: items, per-relay replies, results.

use std::collections::BTreeMap;

use fava_events::EventRecord;
use imbl::OrdMap;
use nostr::prelude::{EventId, Filter, RelayUrl};

/// What a subscription yields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// An event starts matching, or its Event or sources change.
    Event(EventRecord),
    /// An event stopped matching: deleted, replaced, or no longer selected by
    /// the request.
    Removed(EventId),
    /// The current request started asking this relay with these filters.
    RelayAdded {
        relay: RelayUrl,
        filters: Vec<Filter>,
    },
    /// The current request stopped asking this relay.
    RelayRemoved(RelayUrl),
    /// This relay has sent EOSE for every REQ the subscription has on it.
    Eose(RelayUrl),
    /// This relay closed a REQ with this message.
    Closed { relay: RelayUrl, message: String },
}

/// A routed relay's current execution status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayStatus {
    /// Some open REQ is not written on the relay's current connection.
    Pending,
    /// Every open REQ is written on the relay's current connection.
    Active,
    /// The relay closed every REQ, with the last message it sent.
    Closed(String),
}

impl Default for RelayStatus {
    fn default() -> Self {
        Self::Pending
    }
}

/// What this subscription asks from one relay and the relay's current reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelayReply {
    /// The route's narrowed filters, sent to this relay without recomputation.
    pub filters: Vec<Filter>,
    pub status: RelayStatus,
    /// Every open REQ on the current connection has answered with EOSE.
    pub eosed: bool,
    /// The last CLOSED message from this relay, including when another REQ is open.
    pub closed: Option<String>,
    /// Events this relay has sent whose id or signature failed verification,
    /// counted over the relay's lifetime. The relay is kept; the app decides.
    pub invalid_events: u64,
}

/// A subscription's current results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results {
    pub events: OrdMap<EventId, EventRecord>,
    pub relays: BTreeMap<RelayUrl, RelayReply>,
    /// True when routing is settled and every routed relay has eosed or is Closed.
    pub eose: bool,
    /// The last failure reading the event cache, until a later read succeeds.
    pub error: Option<String>,
}

impl Default for Results {
    fn default() -> Self {
        Self {
            events: OrdMap::new(),
            relays: BTreeMap::new(),
            eose: true,
            error: None,
        }
    }
}
