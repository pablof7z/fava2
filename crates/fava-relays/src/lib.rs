//! Demand-led relay and connection state.
//!
//! The owner accepts complete semantic demand snapshots.  It never exposes an
//! app-facing socket operation: transport effects are returned for the assembly
//! loop to execute, and all completions are qualified by the physical
//! connection identity that caused them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fava_events::RelayUrl;
use fava_transport_websocket::{InboundFrame, OutboundFrame};
use nostr::prelude::{Event, EventId, Filter, PublicKey};
use serde_json::Value;
use tokio::sync::watch;

pub const ASSEMBLY_WINDOW: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnectionId(u64);

impl ConnectionId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnectionAttemptId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReqId(u64);

/// Monotonically increasing complete-level revision of the Relays owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelayRevision(u64);

impl RelayRevision {
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for ReqId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "fava-{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReadDemandId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SendDemandId(pub u128);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadDemand {
    pub id: ReadDemandId,
    pub relay: RelayUrl,
    pub filter: Filter,
    pub contributors: BTreeSet<u64>,
    /// Author-qualified plans require the relay's NIP-11 identity document.
    pub relay_author_qualified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendDemand {
    pub id: SendDemandId,
    pub relay: RelayUrl,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub connection: ConnectionId,
    pub text: String,
    /// Captured when the challenge arrived; it never follows later binding.
    pub required_account: Option<PublicKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticationDecision {
    Authenticate { account: PublicKey },
    Decline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticationAttempt {
    NoChallenge,
    Deciding {
        challenge: AuthenticationChallenge,
    },
    Signing {
        challenge: AuthenticationChallenge,
        account: PublicKey,
    },
    Answering {
        challenge: AuthenticationChallenge,
        account: PublicKey,
        event_id: EventId,
    },
    Ended(AuthenticationEnd),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthenticationEnd {
    Declined {
        challenge: AuthenticationChallenge,
    },
    Refused {
        challenge: AuthenticationChallenge,
        message: String,
    },
    Failed {
        challenge: AuthenticationChallenge,
        reason: String,
    },
}

/// The app policy is a narrow decision boundary.  It has no socket, retained
/// work, or signer access.  `None` intentionally keeps the decision pending.
pub trait AuthenticationPolicy: Send + Sync + 'static {
    fn decide(&self, challenge: &AuthenticationChallenge) -> Option<AuthenticationDecision>;
}

#[derive(Debug, Default)]
pub struct Decline;

impl AuthenticationPolicy for Decline {
    fn decide(&self, _: &AuthenticationChallenge) -> Option<AuthenticationDecision> {
        Some(AuthenticationDecision::Decline)
    }
}

#[derive(Debug, Default)]
pub struct Pending;

impl AuthenticationPolicy for Pending {
    fn decide(&self, _: &AuthenticationChallenge) -> Option<AuthenticationDecision> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticationState {
    pub authenticated_as: Option<PublicKey>,
    pub attempt: AuthenticationAttempt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionPhase {
    Open {
        authentication: AuthenticationState,
    },
    Ended {
        reason: String,
        replacement: Option<ConnectionId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionState {
    pub id: ConnectionId,
    pub required_account: Option<PublicKey>,
    pub phase: ConnectionPhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayReadEnd {
    Closed {
        connection: ConnectionId,
        request: ReqId,
        message: String,
    },
    Authentication {
        connection: ConnectionId,
        request: ReqId,
        message: String,
        end: AuthenticationEnd,
    },
}

/// `Stopped` is intentionally not representable here.  That vocabulary is a
/// Subscription projection of this owner-level ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayReadPhase {
    WaitingForConnection,
    Assembling {
        connection: ConnectionId,
        deadline: u64,
    },
    BeforeEose {
        connection: ConnectionId,
        request: ReqId,
    },
    Live {
        connection: ConnectionId,
        request: ReqId,
    },
    WaitingForAuthentication {
        connection: ConnectionId,
        request: ReqId,
        message: String,
    },
    Ended(RelayReadEnd),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelaySendEnd {
    Accepted {
        connection: ConnectionId,
        event_id: EventId,
    },
    Refused {
        connection: ConnectionId,
        event_id: EventId,
        message: String,
    },
    Authentication {
        connection: ConnectionId,
        event_id: EventId,
        message: String,
        end: AuthenticationEnd,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelaySendPhase {
    WaitingForConnection,
    AwaitingOk {
        connection: ConnectionId,
        event_id: EventId,
    },
    WaitingForAuthentication {
        connection: ConnectionId,
        event_id: EventId,
        message: String,
    },
    Ended(RelaySendEnd),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelayDocument {
    pub fields: Value,
    pub self_key: Option<PublicKey>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RelayDocumentState {
    NotLoaded,
    Loading {
        previous: Option<RelayDocument>,
        load: u64,
    },
    Loaded {
        document: RelayDocument,
    },
    LoadFailed {
        previous: Option<RelayDocument>,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelayState {
    pub revision: RelayRevision,
    pub relay: RelayUrl,
    pub document: RelayDocumentState,
    pub connections: Vec<ConnectionState>,
    pub reads: BTreeMap<ReadDemandId, RelayReadPhase>,
    pub sends: BTreeMap<SendDemandId, RelaySendPhase>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    LoadDocument {
        relay: RelayUrl,
        load: u64,
        url: String,
    },
    Connect {
        relay: RelayUrl,
        attempt: ConnectionAttemptId,
        required_account: Option<PublicKey>,
    },
    Send {
        connection: ConnectionId,
        frame: OutboundFrame,
    },
    AcceptEvent {
        relay: RelayUrl,
        event: Event,
    },
}

/// A terminal wire answer retained by Relays until its consumer rereads the
/// complete level. Publications decides whether and how to durably record it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledSend {
    pub id: SendDemandId,
    pub relay: RelayUrl,
    pub event_id: EventId,
    pub outcome: SettledSendOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettledSendOutcome {
    Accepted,
    Refused {
        message: String,
    },
    Authentication {
        end: AuthenticationEnd,
        message: String,
    },
}

#[derive(Debug, Clone)]
struct ReadWork {
    demand: ReadDemand,
    phase: RelayReadPhase,
}

#[derive(Debug, Clone)]
struct SendWork {
    demand: SendDemand,
    phase: RelaySendPhase,
}

#[derive(Debug)]
struct Relay {
    document: RelayDocumentState,
    connections: BTreeMap<ConnectionId, ConnectionState>,
    reads: BTreeMap<ReadDemandId, ReadWork>,
    sends: BTreeMap<SendDemandId, SendWork>,
    attempts: BTreeMap<ConnectionAttemptId, Option<PublicKey>>,
    replacements: BTreeMap<Option<PublicKey>, Vec<ConnectionId>>,
    next_backoff: Option<u64>,
    failures: u32,
}

impl Default for Relay {
    fn default() -> Self {
        Self {
            document: RelayDocumentState::NotLoaded,
            connections: BTreeMap::new(),
            reads: BTreeMap::new(),
            sends: BTreeMap::new(),
            attempts: BTreeMap::new(),
            replacements: BTreeMap::new(),
            next_backoff: None,
            failures: 0,
        }
    }
}

/// Stable Relay views plus the physical sockets and wire work they retain.
pub struct Relays<P: AuthenticationPolicy = Decline> {
    policy: P,
    relays: BTreeMap<RelayUrl, Relay>,
    effects: VecDeque<Effect>,
    next_connection: u64,
    next_attempt: u64,
    next_request: u64,
    now: u64,
    revision: RelayRevision,
    changed: watch::Sender<RelayRevision>,
}

impl Default for Relays<Decline> {
    fn default() -> Self {
        Self::new()
    }
}

impl Relays<Decline> {
    pub fn new() -> Self {
        Self::with_policy(Decline)
    }
}

impl<P: AuthenticationPolicy> Relays<P> {
    pub fn with_policy(policy: P) -> Self {
        let (changed, _) = watch::channel(RelayRevision(0));
        Self {
            policy,
            relays: BTreeMap::new(),
            effects: VecDeque::new(),
            next_connection: 1,
            next_attempt: 1,
            next_request: 1,
            now: 0,
            revision: RelayRevision(0),
            changed,
        }
    }

    /// Subscribe to wake-only changes. Consumers reread complete owner levels
    /// and effects after this signal; it carries no delta.
    pub fn subscribe_changes(&self) -> watch::Receiver<RelayRevision> {
        self.changed.subscribe()
    }

    pub const fn revision(&self) -> RelayRevision {
        self.revision
    }

    /// Reread complete demand levels.  No effect is driven by notifications or
    /// by a poll; callers call this after the owners' wake-only signals.
    pub fn sync(
        &mut self,
        reads: impl IntoIterator<Item = ReadDemand>,
        sends: impl IntoIterator<Item = SendDemand>,
    ) {
        let before = self.change_marker();
        let reads: BTreeMap<_, _> = reads
            .into_iter()
            .map(|demand| (demand.id, demand))
            .collect();
        let sends: BTreeMap<_, _> = sends
            .into_iter()
            .map(|demand| (demand.id, demand))
            .collect();
        let relay_urls: BTreeSet<_> = reads
            .values()
            .map(|d| d.relay.clone())
            .chain(sends.values().map(|d| d.relay.clone()))
            .collect();

        for relay_url in relay_urls.iter() {
            self.relays.entry(relay_url.clone()).or_default();
        }
        for relay_url in self.relays.keys().cloned().collect::<Vec<_>>() {
            let current_reads: BTreeMap<_, _> = reads
                .iter()
                .filter(|(_, d)| d.relay == relay_url)
                .map(|(id, d)| (*id, d.clone()))
                .collect();
            let current_sends: BTreeMap<_, _> = sends
                .iter()
                .filter(|(_, d)| d.relay == relay_url)
                .map(|(id, d)| (*id, d.clone()))
                .collect();
            self.sync_relay(&relay_url, current_reads, current_sends);
        }
        self.drive();
        self.publish_change_if(before);
    }

    pub fn advance_to(&mut self, now: u64) {
        let before = self.change_marker();
        assert!(now >= self.now, "relay clock must not move backwards");
        self.now = now;
        self.drive();
        self.publish_change_if(before);
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        self.effects.drain(..).collect()
    }

    pub fn relay(&self, relay: &RelayUrl) -> Option<RelayState> {
        self.relays.get(relay).map(|state| RelayState {
            revision: self.revision,
            relay: relay.clone(),
            document: state.document.clone(),
            connections: state.connections.values().cloned().collect(),
            reads: state
                .reads
                .iter()
                .map(|(id, work)| (*id, work.phase.clone()))
                .collect(),
            sends: state
                .sends
                .iter()
                .map(|(id, work)| (*id, work.phase.clone()))
                .collect(),
        })
    }

    /// The current complete relay views. Reading them creates no demand.
    pub fn relays(&self) -> Vec<RelayState> {
        self.relays
            .keys()
            .filter_map(|relay| self.relay(relay))
            .collect()
    }

    /// Terminal send work remains Relays-owned until Publications consumes it
    /// through its normal durable transition. Repeated reads are intentional:
    /// recording the same terminal delivery is idempotent.
    pub fn settled_sends(&self) -> Vec<SettledSend> {
        self.relays
            .iter()
            .flat_map(|(relay, state)| {
                state.sends.iter().filter_map(move |(id, work)| {
                    let RelaySendPhase::Ended(end) = &work.phase else {
                        return None;
                    };
                    let (event_id, outcome) = match end {
                        RelaySendEnd::Accepted { event_id, .. } => {
                            (*event_id, SettledSendOutcome::Accepted)
                        }
                        RelaySendEnd::Refused {
                            event_id, message, ..
                        } => (
                            *event_id,
                            SettledSendOutcome::Refused {
                                message: message.clone(),
                            },
                        ),
                        RelaySendEnd::Authentication {
                            event_id,
                            message,
                            end,
                            ..
                        } => (
                            *event_id,
                            SettledSendOutcome::Authentication {
                                end: end.clone(),
                                message: message.clone(),
                            },
                        ),
                    };
                    Some(SettledSend {
                        id: *id,
                        relay: relay.clone(),
                        event_id,
                        outcome,
                    })
                })
            })
            .collect()
    }

    /// The next owner-owned backoff deadline, if any. Assembly schedules one
    /// wake for this deadline; it never polls relay state.
    pub fn wake_at(&self) -> Option<u64> {
        self.relays
            .values()
            .filter_map(|relay| relay.next_backoff)
            .min()
    }

    pub fn nip11_loaded(&mut self, relay: &RelayUrl, load: u64, fields: Value) {
        let before = self.change_marker();
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let RelayDocumentState::Loading { load: current, .. } = state.document else {
            return;
        };
        if current != load {
            return;
        }
        let self_key = fields
            .get("self")
            .and_then(Value::as_str)
            .and_then(|value| value.parse().ok());
        state.document = RelayDocumentState::Loaded {
            document: RelayDocument { fields, self_key },
        };
        self.publish_change_if(before);
    }

    pub fn nip11_failed(&mut self, relay: &RelayUrl, load: u64, reason: impl Into<String>) {
        let before = self.change_marker();
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let RelayDocumentState::Loading {
            previous,
            load: current,
        } = &state.document
        else {
            return;
        };
        if *current != load {
            return;
        }
        state.document = RelayDocumentState::LoadFailed {
            previous: previous.clone(),
            reason: reason.into(),
        };
        self.publish_change_if(before);
    }

    /// Explicit application refresh. It supersedes any still-pending load so
    /// a late completion cannot overwrite this new request.
    pub fn reload_document(&mut self, relay: &RelayUrl) {
        let before = self.change_marker();
        self.relays.entry(relay.clone()).or_default();
        self.start_document_load(relay, true);
        self.publish_change_if(before);
    }

    /// Only a transport completion for the exact pending attempt can mint a
    /// physical identity.  Every successful socket gets a fresh identity.
    pub fn connected(
        &mut self,
        relay: &RelayUrl,
        attempt: ConnectionAttemptId,
    ) -> Option<ConnectionId> {
        let before = self.change_marker();
        let requirement = self.relays.get_mut(relay)?.attempts.remove(&attempt)?;
        let connection = ConnectionId(self.next_connection);
        self.next_connection += 1;
        let state = self.relays.get_mut(relay)?;
        state.connections.insert(
            connection,
            ConnectionState {
                id: connection,
                required_account: requirement,
                phase: ConnectionPhase::Open {
                    authentication: AuthenticationState {
                        authenticated_as: None,
                        attempt: AuthenticationAttempt::NoChallenge,
                    },
                },
            },
        );
        state.failures = 0;
        state.next_backoff = None;
        if let Some(old) = state
            .replacements
            .get_mut(&requirement)
            .and_then(|connections| connections.pop())
        {
            if let Some(ConnectionState {
                phase: ConnectionPhase::Ended { replacement, .. },
                ..
            }) = state.connections.get_mut(&old)
            {
                *replacement = Some(connection);
            }
        }
        self.start_document_load(relay, true);
        self.attach_waiting(relay, connection);
        self.drive();
        self.publish_change_if(before);
        Some(connection)
    }

    pub fn connect_failed(
        &mut self,
        relay: &RelayUrl,
        attempt: ConnectionAttemptId,
        reason: impl Into<String>,
    ) {
        let before = self.change_marker();
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        if state.attempts.remove(&attempt).is_none() {
            return;
        }
        if state
            .reads
            .values()
            .any(|work| !matches!(work.phase, RelayReadPhase::Ended(_)))
            || state
                .sends
                .values()
                .any(|work| !matches!(work.phase, RelaySendPhase::Ended(_)))
        {
            state.failures = state.failures.saturating_add(1);
            state.next_backoff = Some(self.now.saturating_add(backoff(state.failures)));
        }
        let _ = reason.into(); // failure is transport state, never a relay outcome.
        self.publish_change_if(before);
    }

    pub fn socket_lost(
        &mut self,
        relay: &RelayUrl,
        connection: ConnectionId,
        reason: impl Into<String>,
    ) {
        let before = self.change_marker();
        let reason = reason.into();
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let Some(old) = state.connections.get_mut(&connection) else {
            return;
        };
        if !matches!(old.phase, ConnectionPhase::Open { .. }) {
            return;
        }
        let requirement = old.required_account;
        old.phase = ConnectionPhase::Ended {
            reason,
            replacement: None,
        };
        state
            .replacements
            .entry(requirement)
            .or_default()
            .push(connection);
        for work in state.reads.values_mut() {
            if read_connection(&work.phase) == Some(connection)
                && !matches!(work.phase, RelayReadPhase::Ended(_))
            {
                work.phase = RelayReadPhase::WaitingForConnection;
            }
        }
        for work in state.sends.values_mut() {
            if send_connection(&work.phase) == Some(connection)
                && !matches!(work.phase, RelaySendPhase::Ended(_))
            {
                work.phase = RelaySendPhase::WaitingForConnection;
            }
        }
        self.drive();
        self.publish_change_if(before);
    }

    pub fn receive(&mut self, relay: &RelayUrl, connection: ConnectionId, frame: InboundFrame) {
        let before = self.change_marker();
        if !self.is_open(relay, connection) {
            return;
        }
        match frame {
            InboundFrame::Event { event, .. } => self.effects.push_back(Effect::AcceptEvent {
                relay: relay.clone(),
                event,
            }),
            InboundFrame::Eose { subscription_id } => {
                self.eose(relay, connection, &subscription_id)
            }
            InboundFrame::Closed {
                subscription_id,
                message,
            } => self.closed(relay, connection, &subscription_id, message),
            InboundFrame::Ok {
                event_id,
                accepted,
                message,
            } => self.ok(
                relay,
                connection,
                event_id,
                accepted,
                message.unwrap_or_default(),
            ),
            InboundFrame::Auth { challenge } => self.challenge(relay, connection, challenge),
        }
        self.publish_change_if(before);
    }

    /// Completes a possibly asynchronous policy.  A late decision is ignored
    /// unless this exact challenge is still the current deciding attempt.
    pub fn decide_authentication(
        &mut self,
        relay: &RelayUrl,
        connection: ConnectionId,
        challenge: &AuthenticationChallenge,
        decision: AuthenticationDecision,
    ) {
        let before = self.change_marker();
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let Some(conn) = state.connections.get_mut(&connection) else {
            return;
        };
        let ConnectionPhase::Open { authentication } = &mut conn.phase else {
            return;
        };
        if !matches!(&authentication.attempt, AuthenticationAttempt::Deciding { challenge: current } if current == challenge)
        {
            return;
        }
        match decision {
            AuthenticationDecision::Decline => {
                let end = AuthenticationEnd::Declined {
                    challenge: challenge.clone(),
                };
                authentication.attempt = AuthenticationAttempt::Ended(end.clone());
                finish_auth_waiting(state, connection, &end);
            }
            AuthenticationDecision::Authenticate { account } => {
                if conn
                    .required_account
                    .is_some_and(|required| required != account)
                {
                    let end = AuthenticationEnd::Failed {
                        challenge: challenge.clone(),
                        reason: "chosen account is incompatible with connection".into(),
                    };
                    authentication.attempt = AuthenticationAttempt::Ended(end.clone());
                    finish_auth_waiting(state, connection, &end);
                } else {
                    if conn.required_account.is_none() {
                        conn.required_account = Some(account);
                    }
                    authentication.attempt = AuthenticationAttempt::Signing {
                        challenge: challenge.clone(),
                        account,
                    };
                }
            }
        }
        self.publish_change_if(before);
    }

    fn change_marker(&self) -> (Vec<RelayState>, VecDeque<Effect>, Option<u64>) {
        (self.relays(), self.effects.clone(), self.wake_at())
    }

    fn publish_change_if(&mut self, before: (Vec<RelayState>, VecDeque<Effect>, Option<u64>)) {
        if before != self.change_marker() {
            self.revision.0 += 1;
            self.changed.send_replace(self.revision);
        }
    }

    fn sync_relay(
        &mut self,
        relay: &RelayUrl,
        reads: BTreeMap<ReadDemandId, ReadDemand>,
        sends: BTreeMap<SendDemandId, SendDemand>,
    ) {
        if reads.values().any(|d| d.relay_author_qualified) {
            self.start_document_load(relay, false);
        }
        let state = self.relays.get_mut(relay).expect("relay was inserted");

        for id in state
            .reads
            .keys()
            .copied()
            .filter(|id| !reads.contains_key(id))
            .collect::<Vec<_>>()
        {
            let work = state.reads.remove(&id).expect("key existed");
            if let Some((connection, request)) = live_request(&work.phase) {
                let remaining = state
                    .reads
                    .values()
                    .any(|other| live_request(&other.phase) == Some((connection, request)));
                if !remaining {
                    self.effects.push_back(Effect::Send {
                        connection,
                        frame: OutboundFrame::Close {
                            subscription_id: request.to_string(),
                        },
                    });
                }
            }
        }
        state.sends.retain(|id, _| sends.contains_key(id));
        for (id, demand) in reads {
            state
                .reads
                .entry(id)
                .and_modify(|work| work.demand = demand.clone())
                .or_insert(ReadWork {
                    demand,
                    phase: RelayReadPhase::WaitingForConnection,
                });
        }
        for (id, demand) in sends {
            state
                .sends
                .entry(id)
                .and_modify(|work| work.demand = demand.clone())
                .or_insert(SendWork {
                    demand,
                    phase: RelaySendPhase::WaitingForConnection,
                });
        }
    }

    fn drive(&mut self) {
        let relays: Vec<_> = self.relays.keys().cloned().collect();
        for relay in relays {
            let open: Vec<_> = self.relays[&relay]
                .connections
                .values()
                .filter(|connection| matches!(connection.phase, ConnectionPhase::Open { .. }))
                .map(|connection| connection.id)
                .collect();
            for connection in open {
                self.attach_waiting(&relay, connection);
            }
            self.start_connections(&relay);
            self.freeze_assemblies(&relay);
        }
    }

    fn start_connections(&mut self, relay: &RelayUrl) {
        let Some(state) = self.relays.get(relay) else {
            return;
        };
        if state
            .next_backoff
            .is_some_and(|deadline| self.now < deadline)
        {
            return;
        }
        let requirements: BTreeSet<Option<PublicKey>> = state
            .sends
            .values()
            .filter(|w| matches!(w.phase, RelaySendPhase::WaitingForConnection))
            .map(|w| Some(w.demand.event.pubkey))
            .chain(
                state
                    .reads
                    .values()
                    .filter(|w| matches!(w.phase, RelayReadPhase::WaitingForConnection))
                    .map(|_| None),
            )
            .collect();
        for requirement in requirements {
            if self.compatible_open(relay, requirement).is_none()
                && !self.relays[relay]
                    .attempts
                    .values()
                    .any(|pending| *pending == requirement)
            {
                let attempt = ConnectionAttemptId(self.next_attempt);
                self.next_attempt += 1;
                self.relays
                    .get_mut(relay)
                    .unwrap()
                    .attempts
                    .insert(attempt, requirement);
                self.effects.push_back(Effect::Connect {
                    relay: relay.clone(),
                    attempt,
                    required_account: requirement,
                });
            }
        }
    }

    fn attach_waiting(&mut self, relay: &RelayUrl, connection: ConnectionId) {
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        if is_unbound_deciding(&state.connections[&connection]) {
            return;
        }
        let mut required = state.connections[&connection].required_account;
        loop {
            let next = state.sends.iter().find_map(|(id, work)| {
                (matches!(work.phase, RelaySendPhase::WaitingForConnection)
                    && required.is_none_or(|account| account == work.demand.event.pubkey))
                .then_some(*id)
            });
            let Some(id) = next else { break };
            let work = state.sends.get_mut(&id).expect("send existed");
            required.get_or_insert(work.demand.event.pubkey);
            let event = work.demand.event.clone();
            work.phase = RelaySendPhase::AwaitingOk {
                connection,
                event_id: event.id,
            };
            self.effects.push_back(Effect::Send {
                connection,
                frame: OutboundFrame::Event { event },
            });
        }
        state
            .connections
            .get_mut(&connection)
            .unwrap()
            .required_account = required;

        let reads: Vec<_> = state
            .reads
            .iter()
            .filter_map(|(id, work)| {
                matches!(work.phase, RelayReadPhase::WaitingForConnection).then_some(*id)
            })
            .collect();
        for id in reads {
            let filter = state.reads[&id].demand.filter.clone();
            let covered = state.reads.iter().find_map(|(other_id, other)| {
                (*other_id != id && filter_covers(&other.demand.filter, &filter))
                    .then(|| match other.phase {
                        RelayReadPhase::BeforeEose {
                            connection: current,
                            request,
                        } if current == connection => Some(RelayReadPhase::BeforeEose {
                            connection,
                            request,
                        }),
                        RelayReadPhase::Live {
                            connection: current,
                            request,
                        } if current == connection => Some(RelayReadPhase::Live {
                            connection,
                            request,
                        }),
                        _ => None,
                    })
                    .flatten()
            });
            let deadline = state
                .reads
                .values()
                .filter_map(|other| match other.phase {
                    RelayReadPhase::Assembling {
                        connection: current,
                        deadline,
                    } if current == connection => Some(deadline),
                    _ => None,
                })
                .min()
                .unwrap_or(self.now + ASSEMBLY_WINDOW);
            state.reads.get_mut(&id).unwrap().phase =
                covered.unwrap_or(RelayReadPhase::Assembling {
                    connection,
                    deadline,
                });
        }
    }

    fn freeze_assemblies(&mut self, relay: &RelayUrl) {
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let groups: BTreeSet<_> = state
            .reads
            .values()
            .filter_map(|work| match work.phase {
                RelayReadPhase::Assembling {
                    connection,
                    deadline,
                } if deadline <= self.now => Some((connection, deadline)),
                _ => None,
            })
            .collect();
        for (connection, deadline) in groups {
            let ids: Vec<_> = state.reads.iter().filter_map(|(id, work)| matches!(work.phase, RelayReadPhase::Assembling { connection: c, deadline: d } if c == connection && d == deadline).then_some(*id)).collect();
            if ids.is_empty() {
                continue;
            }
            let request = ReqId(self.next_request);
            self.next_request += 1;
            let filters = ids
                .iter()
                .map(|id| state.reads[id].demand.filter.clone())
                .collect();
            for id in ids {
                state.reads.get_mut(&id).unwrap().phase = RelayReadPhase::BeforeEose {
                    connection,
                    request,
                };
            }
            self.effects.push_back(Effect::Send {
                connection,
                frame: OutboundFrame::Req {
                    subscription_id: request.to_string(),
                    filters,
                },
            });
        }
    }

    fn eose(&mut self, relay: &RelayUrl, connection: ConnectionId, request: &str) {
        let Ok(number) = request.strip_prefix("fava-").unwrap_or("").parse::<u64>() else {
            return;
        };
        let request = ReqId(number);
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        for work in state.reads.values_mut() {
            if matches!(work.phase, RelayReadPhase::BeforeEose { connection: c, request: r } if c == connection && r == request)
            {
                work.phase = RelayReadPhase::Live {
                    connection,
                    request,
                };
            }
        }
    }

    fn closed(
        &mut self,
        relay: &RelayUrl,
        connection: ConnectionId,
        request: &str,
        message: String,
    ) {
        let Ok(number) = request.strip_prefix("fava-").unwrap_or("").parse::<u64>() else {
            return;
        };
        let request = ReqId(number);
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let auth_end = current_auth_end(state, connection);
        for work in state.reads.values_mut() {
            if live_request(&work.phase) != Some((connection, request)) {
                continue;
            }
            work.phase = if message.starts_with("auth-required:") {
                if let Some(end) = auth_end.clone() {
                    RelayReadPhase::Ended(RelayReadEnd::Authentication {
                        connection,
                        request,
                        message: message.clone(),
                        end,
                    })
                } else {
                    RelayReadPhase::WaitingForAuthentication {
                        connection,
                        request,
                        message: message.clone(),
                    }
                }
            } else {
                RelayReadPhase::Ended(RelayReadEnd::Closed {
                    connection,
                    request,
                    message: message.clone(),
                })
            };
        }
    }

    fn ok(
        &mut self,
        relay: &RelayUrl,
        connection: ConnectionId,
        event_id: EventId,
        accepted: bool,
        message: String,
    ) {
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        let auth_end = current_auth_end(state, connection);
        for work in state.sends.values_mut() {
            if !matches!(work.phase, RelaySendPhase::AwaitingOk { connection: c, event_id: id } if c == connection && id == event_id)
            {
                continue;
            }
            work.phase = if accepted {
                RelaySendPhase::Ended(RelaySendEnd::Accepted {
                    connection,
                    event_id,
                })
            } else if message.starts_with("auth-required:") {
                if let Some(end) = auth_end.clone() {
                    RelaySendPhase::Ended(RelaySendEnd::Authentication {
                        connection,
                        event_id,
                        message: message.clone(),
                        end,
                    })
                } else {
                    RelaySendPhase::WaitingForAuthentication {
                        connection,
                        event_id,
                        message: message.clone(),
                    }
                }
            } else {
                RelaySendPhase::Ended(RelaySendEnd::Refused {
                    connection,
                    event_id,
                    message: message.clone(),
                })
            };
        }
    }

    fn challenge(&mut self, relay: &RelayUrl, connection: ConnectionId, text: String) {
        let challenge = {
            let Some(state) = self.relays.get_mut(relay) else {
                return;
            };
            let Some(conn) = state.connections.get_mut(&connection) else {
                return;
            };
            let ConnectionPhase::Open { authentication } = &mut conn.phase else {
                return;
            };
            let challenge = AuthenticationChallenge {
                relay: relay.clone(),
                connection,
                text,
                required_account: conn.required_account,
            };
            authentication.attempt = AuthenticationAttempt::Deciding {
                challenge: challenge.clone(),
            };
            challenge
        };
        if let Some(decision) = self.policy.decide(&challenge) {
            self.decide_authentication(relay, connection, &challenge, decision);
        }
    }

    fn compatible_open(
        &self,
        relay: &RelayUrl,
        requirement: Option<PublicKey>,
    ) -> Option<ConnectionId> {
        self.relays
            .get(relay)?
            .connections
            .values()
            .find(|connection| {
                matches!(connection.phase, ConnectionPhase::Open { .. })
                    && match requirement {
                        Some(account) => {
                            connection
                                .required_account
                                .is_none_or(|required| required == account)
                                && !is_unbound_deciding(connection)
                        }
                        None => true,
                    }
            })
            .map(|connection| connection.id)
    }

    fn is_open(&self, relay: &RelayUrl, connection: ConnectionId) -> bool {
        self.relays
            .get(relay)
            .and_then(|state| state.connections.get(&connection))
            .is_some_and(|connection| matches!(connection.phase, ConnectionPhase::Open { .. }))
    }

    fn start_document_load(&mut self, relay: &RelayUrl, replacement: bool) {
        let Some(state) = self.relays.get_mut(relay) else {
            return;
        };
        if matches!(state.document, RelayDocumentState::Loading { .. }) && !replacement {
            return;
        }
        let previous = match &state.document {
            RelayDocumentState::Loaded { document } => Some(document.clone()),
            RelayDocumentState::Loading { previous, .. }
            | RelayDocumentState::LoadFailed { previous, .. } => previous.clone(),
            RelayDocumentState::NotLoaded => None,
        };
        let load = match state.document {
            RelayDocumentState::Loading { load, .. } => load + 1,
            _ => 1,
        };
        state.document = RelayDocumentState::Loading { previous, load };
        self.effects.push_back(Effect::LoadDocument {
            relay: relay.clone(),
            load,
            url: nip11_url(relay),
        });
    }
}

fn backoff(failures: u32) -> u64 {
    1_u64 << failures.saturating_sub(1).min(6)
}

/// Whether a frozen request is a safe superset of a later semantic filter.
/// A limited or NIP-50 request is reused only when exactly equal: otherwise a
/// relay's bounded result could be presented as complete acquisition coverage.
fn filter_covers(cover: &Filter, need: &Filter) -> bool {
    fn sets_cover<T: Ord>(cover: &Option<BTreeSet<T>>, need: &Option<BTreeSet<T>>) -> bool {
        match (cover, need) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(cover), Some(need)) => cover.is_superset(need),
        }
    }
    if !sets_cover(&cover.ids, &need.ids)
        || !sets_cover(&cover.authors, &need.authors)
        || !sets_cover(&cover.kinds, &need.kinds)
        || cover.search != need.search
        || (cover.limit.is_some() && cover.limit != need.limit)
    {
        return false;
    }
    if cover
        .since
        .is_some_and(|since| need.since.is_none_or(|required| since > required))
        || cover
            .until
            .is_some_and(|until| need.until.is_none_or(|required| until < required))
    {
        return false;
    }
    cover.generic_tags.iter().all(|(tag, values)| {
        need.generic_tags
            .get(tag)
            .is_some_and(|required| values.is_superset(required))
    }) && need
        .generic_tags
        .iter()
        .all(|(tag, _)| cover.generic_tags.contains_key(tag))
}

fn nip11_url(relay: &RelayUrl) -> String {
    let raw = relay.to_string();
    raw.strip_prefix("wss://")
        .map(|rest| format!("https://{rest}"))
        .or_else(|| {
            raw.strip_prefix("ws://")
                .map(|rest| format!("http://{rest}"))
        })
        .unwrap_or(raw)
}

fn is_unbound_deciding(connection: &ConnectionState) -> bool {
    connection.required_account.is_none()
        && matches!(
            connection.phase,
            ConnectionPhase::Open {
                authentication: AuthenticationState {
                    attempt: AuthenticationAttempt::Deciding { .. },
                    ..
                }
            }
        )
}
fn read_connection(phase: &RelayReadPhase) -> Option<ConnectionId> {
    match phase {
        RelayReadPhase::Assembling { connection, .. }
        | RelayReadPhase::BeforeEose { connection, .. }
        | RelayReadPhase::Live { connection, .. }
        | RelayReadPhase::WaitingForAuthentication { connection, .. } => Some(*connection),
        RelayReadPhase::WaitingForConnection | RelayReadPhase::Ended(_) => None,
    }
}
fn send_connection(phase: &RelaySendPhase) -> Option<ConnectionId> {
    match phase {
        RelaySendPhase::AwaitingOk { connection, .. }
        | RelaySendPhase::WaitingForAuthentication { connection, .. } => Some(*connection),
        RelaySendPhase::WaitingForConnection | RelaySendPhase::Ended(_) => None,
    }
}
fn live_request(phase: &RelayReadPhase) -> Option<(ConnectionId, ReqId)> {
    match phase {
        RelayReadPhase::BeforeEose {
            connection,
            request,
        }
        | RelayReadPhase::Live {
            connection,
            request,
        } => Some((*connection, *request)),
        _ => None,
    }
}
fn current_auth_end(state: &Relay, connection: ConnectionId) -> Option<AuthenticationEnd> {
    let ConnectionPhase::Open { authentication } = &state.connections.get(&connection)?.phase
    else {
        return None;
    };
    match &authentication.attempt {
        AuthenticationAttempt::Ended(end) => Some(end.clone()),
        _ => None,
    }
}
fn finish_auth_waiting(state: &mut Relay, connection: ConnectionId, end: &AuthenticationEnd) {
    for work in state.reads.values_mut() {
        if let RelayReadPhase::WaitingForAuthentication {
            connection: current,
            request,
            message,
        } = &work.phase
            && *current == connection
        {
            work.phase = RelayReadPhase::Ended(RelayReadEnd::Authentication {
                connection,
                request: *request,
                message: message.clone(),
                end: end.clone(),
            });
        }
    }
    for work in state.sends.values_mut() {
        if let RelaySendPhase::WaitingForAuthentication {
            connection: current,
            event_id,
            message,
        } = &work.phase
            && *current == connection
        {
            work.phase = RelaySendPhase::Ended(RelaySendEnd::Authentication {
                connection,
                event_id: *event_id,
                message: message.clone(),
                end: end.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

    fn relay() -> RelayUrl {
        "wss://relay.example".parse().unwrap()
    }
    fn read(id: u64) -> ReadDemand {
        read_with_kind(id, Kind::TextNote)
    }
    fn read_with_kind(id: u64, kind: Kind) -> ReadDemand {
        ReadDemand {
            id: ReadDemandId(id),
            relay: relay(),
            filter: Filter::new().kind(kind),
            contributors: BTreeSet::from([id]),
            relay_author_qualified: false,
        }
    }
    fn send(id: u64, keys: &Keys) -> SendDemand {
        SendDemand {
            id: SendDemandId(id.into()),
            relay: relay(),
            event: EventBuilder::new(Kind::TextNote, "test")
                .finalize(keys)
                .unwrap(),
        }
    }
    fn connect(owner: &mut Relays<impl AuthenticationPolicy>) -> ConnectionId {
        let attempt = owner
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Connect { attempt, .. } => Some(attempt),
                _ => None,
            })
            .unwrap();
        owner.connected(&relay(), attempt).unwrap()
    }

    fn take_request_with_filters(
        owner: &mut Relays<impl AuthenticationPolicy>,
    ) -> (String, Vec<Filter>) {
        let requests: Vec<_> = owner
            .take_effects()
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Send {
                    frame:
                        OutboundFrame::Req {
                            subscription_id,
                            filters,
                        },
                    ..
                } => Some((subscription_id, filters)),
                _ => None,
            })
            .collect();
        assert_eq!(requests.len(), 1, "exactly one REQ must be assembled");
        requests.into_iter().next().unwrap()
    }

    fn take_request(owner: &mut Relays<impl AuthenticationPolicy>) -> String {
        take_request_with_filters(owner).0
    }

    #[test]
    fn reads_batch_before_the_deadline_and_eose_makes_them_live() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.take_effects();
        owner.sync([read(1), read(2)], []);
        owner.advance_to(ASSEMBLY_WINDOW);
        let (request, filters) = take_request_with_filters(&mut owner);
        assert_eq!(filters.len(), 2, "both reads are compiled into the REQ");

        owner.receive(
            &relay(),
            connection,
            InboundFrame::Eose {
                subscription_id: request,
            },
        );
        for id in [ReadDemandId(1), ReadDemandId(2)] {
            assert!(matches!(
                owner.relay(&relay()).unwrap().reads[&id],
                RelayReadPhase::Live { connection: current, .. } if current == connection
            ));
        }
    }

    #[test]
    fn current_connection_ok_acceptance_ends_the_send() {
        let keys = Keys::generate();
        let demand = send(1, &keys);
        let event_id = demand.event.id;
        let mut owner = Relays::new();
        owner.sync([], [demand]);
        let connection = connect(&mut owner);
        owner.take_effects();
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Ok {
                event_id,
                accepted: true,
                message: None,
            },
        );
        assert!(matches!(
            owner.relay(&relay()).unwrap().sends[&SendDemandId(1)],
            RelaySendPhase::Ended(RelaySendEnd::Accepted { connection: current, event_id: id })
                if current == connection && id == event_id
        ));
    }

    #[test]
    fn replacement_rejects_stale_eose_and_closed() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let old = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW);
        let old_request = take_request(&mut owner);
        owner.socket_lost(&relay(), old, "lost");
        let replacement = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW + 1);
        let replacement_request = take_request(&mut owner);

        owner.receive(
            &relay(),
            old,
            InboundFrame::Eose {
                subscription_id: old_request.clone(),
            },
        );
        owner.receive(
            &relay(),
            old,
            InboundFrame::Closed {
                subscription_id: old_request,
                message: "stale close".into(),
            },
        );
        assert!(matches!(
            owner.relay(&relay()).unwrap().reads[&ReadDemandId(1)],
            RelayReadPhase::BeforeEose { connection, request }
                if connection == replacement && request.to_string() == replacement_request
        ));
    }

    #[test]
    fn reset_recreates_only_unfinished_work() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW);
        let ended_request = take_request(&mut owner);
        owner.sync([read(1), read_with_kind(2, Kind::Reaction)], []);
        owner.advance_to(ASSEMBLY_WINDOW + 1);
        let _unfinished_request = take_request(&mut owner);
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Closed {
                subscription_id: ended_request,
                message: "finished".into(),
            },
        );

        owner.socket_lost(&relay(), connection, "lost");
        let state = owner.relay(&relay()).unwrap();
        assert!(matches!(
            state.reads[&ReadDemandId(1)],
            RelayReadPhase::Ended(RelayReadEnd::Closed { .. })
        ));
        assert!(matches!(
            state.reads[&ReadDemandId(2)],
            RelayReadPhase::WaitingForConnection
        ));
    }

    #[test]
    fn auth_required_event_ends_declined_without_auth_frame() {
        let keys = Keys::generate();
        let demand = send(1, &keys);
        let event_id = demand.event.id;
        let mut owner = Relays::new();
        owner.sync([], [demand]);
        let connection = connect(&mut owner);
        owner.take_effects();
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "please authenticate".into(),
            },
        );
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Ok {
                event_id,
                accepted: false,
                message: Some("auth-required: please authenticate".into()),
            },
        );
        assert!(matches!(
            owner.relay(&relay()).unwrap().sends[&SendDemandId(1)],
            RelaySendPhase::Ended(RelaySendEnd::Authentication {
                end: AuthenticationEnd::Declined { .. },
                ..
            })
        ));
        assert!(!owner.take_effects().into_iter().any(|effect| matches!(
            effect,
            Effect::Send {
                frame: OutboundFrame::Auth { .. },
                ..
            }
        )));
    }

    #[test]
    fn unsolicited_challenge_declines_without_stopping_live_work() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW);
        let request = take_request(&mut owner);
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Eose {
                subscription_id: request,
            },
        );
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "unsolicited".into(),
            },
        );
        let state = owner.relay(&relay()).unwrap();
        assert!(matches!(
            state.reads[&ReadDemandId(1)],
            RelayReadPhase::Live { .. }
        ));
        assert!(matches!(
            state.connections[0].phase,
            ConnectionPhase::Open {
                authentication: AuthenticationState {
                    attempt: AuthenticationAttempt::Ended(AuthenticationEnd::Declined { .. }),
                    ..
                }
            }
        ));
        assert!(!owner.take_effects().into_iter().any(|effect| matches!(
            effect,
            Effect::Send {
                frame: OutboundFrame::Auth { .. },
                ..
            }
        )));
    }

    #[test]
    fn fixed_window_and_last_contributor_close() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW);
        let request = owner
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Send {
                    frame:
                        OutboundFrame::Req {
                            subscription_id, ..
                        },
                    ..
                } => Some(subscription_id),
                _ => None,
            })
            .unwrap();
        owner.sync([read(1), read(2)], []); // after handoff, equal demand attaches
        owner.sync([read(2)], []);
        assert!(owner.take_effects().is_empty());
        owner.sync([], []);
        assert!(owner.take_effects().into_iter().any(|effect| matches!(effect, Effect::Send { connection: c, frame: OutboundFrame::Close { subscription_id } } if c == connection && subscription_id == request)));
    }

    #[test]
    fn replacement_rejects_stale_ok_and_preserves_event_id() {
        let keys = Keys::generate();
        let event = send(1, &keys);
        let id = event.event.id;
        let mut owner = Relays::new();
        owner.sync([], [event]);
        let old = connect(&mut owner);
        let _ = owner.take_effects();
        owner.socket_lost(&relay(), old, "lost");
        let replacement = connect(&mut owner);
        let effects = owner.take_effects();
        assert_ne!(old, replacement);
        assert!(effects.into_iter().any(|effect| matches!(effect, Effect::Send { connection, frame: OutboundFrame::Event { event } } if connection == replacement && event.id == id)));
        owner.receive(
            &relay(),
            old,
            InboundFrame::Ok {
                event_id: id,
                accepted: true,
                message: None,
            },
        );
        assert!(
            matches!(owner.relay(&relay()).unwrap().sends[&SendDemandId(1)], RelaySendPhase::AwaitingOk { connection, .. } if connection == replacement)
        );
    }

    #[test]
    fn decline_stops_only_auth_blocked_work_and_emits_no_auth() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW);
        let request = owner
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Send {
                    frame:
                        OutboundFrame::Req {
                            subscription_id, ..
                        },
                    ..
                } => Some(subscription_id),
                _ => None,
            })
            .unwrap();
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "c".into(),
            },
        );
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Closed {
                subscription_id: request,
                message: "auth-required: please authenticate".into(),
            },
        );
        assert!(matches!(
            owner.relay(&relay()).unwrap().reads[&ReadDemandId(1)],
            RelayReadPhase::Ended(RelayReadEnd::Authentication {
                end: AuthenticationEnd::Declined { .. },
                ..
            })
        ));
        assert!(!owner.take_effects().into_iter().any(|effect| matches!(
            effect,
            Effect::Send {
                frame: OutboundFrame::Auth { .. },
                ..
            }
        )));
    }

    #[test]
    fn unbound_pending_challenge_does_not_capture_authored_send() {
        let keys = Keys::generate();
        let mut owner = Relays::with_policy(Pending);
        owner.sync([read(1)], []);
        let first = connect(&mut owner);
        owner.take_effects();
        owner.receive(
            &relay(),
            first,
            InboundFrame::Auth {
                challenge: "one".into(),
            },
        );
        owner.sync([read(1)], [send(1, &keys)]);
        let second = connect(&mut owner);
        assert_ne!(first, second);
        assert_eq!(
            owner
                .relay(&relay())
                .unwrap()
                .connections
                .iter()
                .find(|connection| connection.id == first)
                .unwrap()
                .required_account,
            None
        );
    }

    #[test]
    fn replacement_links_the_ended_socket_and_reloads_nip11() {
        let mut owner = Relays::new();
        let mut qualified = read(1);
        qualified.relay_author_qualified = true;
        owner.sync([qualified], []);
        let initial = owner.take_effects();
        let first_load = initial
            .iter()
            .find_map(|effect| match effect {
                Effect::LoadDocument { load, .. } => Some(*load),
                _ => None,
            })
            .unwrap();
        let first_attempt = initial
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Connect { attempt, .. } => Some(attempt),
                _ => None,
            })
            .unwrap();
        let first = owner.connected(&relay(), first_attempt).unwrap();
        let replacement_load = owner
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::LoadDocument { load, .. } => Some(load),
                _ => None,
            })
            .unwrap();
        assert_ne!(first_load, replacement_load);
        owner.nip11_loaded(&relay(), first_load, serde_json::json!({"name": "stale"}));
        assert!(matches!(
            owner.relay(&relay()).unwrap().document,
            RelayDocumentState::Loading { load, .. } if load == replacement_load
        ));
        owner.nip11_loaded(
            &relay(),
            replacement_load,
            serde_json::json!({"name": "fresh"}),
        );
        owner.socket_lost(&relay(), first, "reset");
        let replacement = connect(&mut owner);
        assert!(matches!(
            owner
                .relay(&relay())
                .unwrap()
                .connections
                .iter()
                .find(|connection| connection.id == first)
                .unwrap()
                .phase,
            ConnectionPhase::Ended {
                replacement: Some(next),
                ..
            } if next == replacement
        ));
    }

    #[test]
    fn failures_keep_retrying_only_while_demand_remains() {
        let mut owner = Relays::new();
        owner.sync([read(1)], []);
        let first = owner
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Connect { attempt, .. } => Some(attempt),
                _ => None,
            })
            .unwrap();
        owner.connect_failed(&relay(), first, "offline");
        owner.advance_to(0);
        assert!(
            !owner
                .take_effects()
                .into_iter()
                .any(|effect| matches!(effect, Effect::Connect { .. }))
        );
        owner.advance_to(1);
        let second = owner
            .take_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Connect { attempt, .. } => Some(attempt),
                _ => None,
            })
            .unwrap();
        owner.connect_failed(&relay(), second, "still offline");
        owner.advance_to(3);
        assert!(
            owner
                .take_effects()
                .into_iter()
                .any(|effect| matches!(effect, Effect::Connect { .. }))
        );
        owner.sync([], []);
        owner.advance_to(100);
        assert!(
            !owner
                .take_effects()
                .into_iter()
                .any(|effect| matches!(effect, Effect::Connect { .. }))
        );
    }

    #[test]
    fn replacement_challenge_rejects_late_policy_and_keeps_its_snapshot() {
        let mut owner = Relays::with_policy(Pending);
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.advance_to(ASSEMBLY_WINDOW);
        let request = take_request(&mut owner);
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "first".into(),
            },
        );
        let first = deciding_challenge(&owner);
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Closed {
                subscription_id: request,
                message: "auth-required: first challenge".into(),
            },
        );
        assert!(matches!(
            owner.relay(&relay()).unwrap().reads[&ReadDemandId(1)],
            RelayReadPhase::WaitingForAuthentication { .. }
        ));
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "second".into(),
            },
        );
        let second = deciding_challenge(&owner);
        owner.decide_authentication(
            &relay(),
            connection,
            &first,
            AuthenticationDecision::Decline,
        );
        assert!(matches!(
            owner.relay(&relay()).unwrap().reads[&ReadDemandId(1)],
            RelayReadPhase::WaitingForAuthentication { .. }
        ));
        let alice = Keys::generate().public_key();
        owner.decide_authentication(
            &relay(),
            connection,
            &second,
            AuthenticationDecision::Authenticate { account: alice },
        );
        let current = &owner.relay(&relay()).unwrap().connections[0];
        assert_eq!(current.required_account, Some(alice));
        assert!(matches!(
            current.phase,
            ConnectionPhase::Open {
                authentication: AuthenticationState {
                    attempt: AuthenticationAttempt::Signing { ref challenge, .. },
                    ..
                }
            } if challenge == &second && challenge.required_account == None
        ));
    }

    #[test]
    fn later_challenge_replaces_an_unbound_declined_attempt() {
        let mut owner = Relays::with_policy(Pending);
        owner.sync([read(1)], []);
        let connection = connect(&mut owner);
        owner.take_effects();
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "first".into(),
            },
        );
        let first = deciding_challenge(&owner);
        owner.decide_authentication(
            &relay(),
            connection,
            &first,
            AuthenticationDecision::Decline,
        );
        owner.receive(
            &relay(),
            connection,
            InboundFrame::Auth {
                challenge: "second".into(),
            },
        );

        let current = &owner.relay(&relay()).unwrap().connections[0];
        assert_eq!(current.required_account, None);
        assert!(matches!(
            current.phase,
            ConnectionPhase::Open {
                authentication: AuthenticationState {
                    authenticated_as: None,
                    attempt: AuthenticationAttempt::Deciding { ref challenge },
                }
            } if challenge.text == "second" && challenge.required_account == None
        ));
    }

    #[test]
    fn authored_send_binds_its_connection_without_an_account() {
        let keys = Keys::generate();
        let author = keys.public_key();
        let mut owner = Relays::new();
        owner.sync([], [send(1, &keys)]);
        let connection = connect(&mut owner);

        let state = owner.relay(&relay()).unwrap();
        assert_eq!(state.connections[0].id, connection);
        assert_eq!(state.connections[0].required_account, Some(author));
    }

    #[test]
    fn a_connection_bound_to_alice_never_binds_to_bob() {
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_key = alice.public_key();
        let bob_key = bob.public_key();
        let mut owner = Relays::new();
        owner.sync([], [send(1, &alice)]);
        let alice_connection = connect(&mut owner);
        owner.take_effects();

        owner.sync([], [send(1, &alice), send(2, &bob)]);
        let bob_connection = connect(&mut owner);
        let state = owner.relay(&relay()).unwrap();
        assert_ne!(alice_connection, bob_connection);
        assert_eq!(
            state
                .connections
                .iter()
                .find(|connection| connection.id == alice_connection)
                .unwrap()
                .required_account,
            Some(alice_key)
        );
        assert_eq!(
            state
                .connections
                .iter()
                .find(|connection| connection.id == bob_connection)
                .unwrap()
                .required_account,
            Some(bob_key)
        );
    }

    fn deciding_challenge(owner: &Relays<Pending>) -> AuthenticationChallenge {
        match &owner.relay(&relay()).unwrap().connections[0].phase {
            ConnectionPhase::Open {
                authentication:
                    AuthenticationState {
                        attempt: AuthenticationAttempt::Deciding { challenge },
                        ..
                    },
            } => challenge.clone(),
            state => panic!("expected deciding challenge, got {state:?}"),
        }
    }
}
