//! Durable, local-first publication ownership.
//!
//! This crate defines the storage contract.  Backends receive complete opaque
//! owner levels; publication policy never depends on a database API.

use std::collections::{BTreeMap, BTreeSet, VecDeque, btree_map::Entry};
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_accounts::{Accounts, SigningRequest, SigningRequestPhase};
use fava_events::{AcceptanceError, Clock, EventRecord, EventStore, Events, RelayUrl, SystemClock};
use fava_relays::{RelaySend, RelaySendEnd, RelaySendPhase, RelaySendState, Relays};
use fava_routing::{Route, RouteRequest, Routing};
use nostr::prelude::{Event, EventBuilder, EventId, Kind, PublicKey, Tag, Tags, Timestamp};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

/// Stable identity of one accepted app intention.  It is deliberately distinct
/// from a Nostr event id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicationId(u128);

impl PublicationId {
    /// Allocates a new process-unique publication identity.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_publications::PublicationId;
    ///
    /// assert_ne!(PublicationId::new(), PublicationId::new());
    /// ```
    pub fn new() -> Self {
        /// Monotonic tie-breaker for identities created in the same nanosecond.
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        Self((nanos << 32) | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32))
    }

    /// Stable process and persistence identity used to correlate semantic
    /// send demand with the corresponding relay-owned wire work.
    pub const fn get(self) -> u128 {
        self.0
    }

    fn parse(value: &str) -> Result<Self, StoreFailure> {
        u128::from_str_radix(value, 16)
            .map(Self)
            .map_err(|_| StoreFailure::new("invalid persisted publication id"))
    }
}

impl Default for PublicationId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for PublicationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", self.0)
    }
}

/// The app supplies one complete event input and one destination mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationInput {
    event: EventInput,
    write_relays: WriteRelays,
}

impl PublicationInput {
    /// Creates unsigned publication input that Publications will materialize.
    ///
    /// # Arguments
    ///
    /// * `event` - The builder to sign using the selected account.
    /// * `write_relays` - The explicit or routed destination policy.
    pub fn builder(event: EventBuilder, write_relays: WriteRelays) -> Self {
        Self {
            event: EventInput::Builder(event),
            write_relays,
        }
    }

    /// Creates publication input for an already signed event.
    ///
    /// # Arguments
    ///
    /// * `event` - The exact signed event to submit to Events.
    /// * `write_relays` - The explicit or routed destination policy.
    pub fn signed(event: Event, write_relays: WriteRelays) -> Self {
        Self {
            event: EventInput::Signed(event),
            write_relays,
        }
    }

    /// Returns the signed event or unsigned builder supplied by the app.
    pub fn event(&self) -> &EventInput {
        &self.event
    }
    /// Returns the destination policy fixed for this publication.
    pub fn write_relays(&self) -> &WriteRelays {
        &self.write_relays
    }
}

impl From<EventBuilder> for PublicationInput {
    fn from(event: EventBuilder) -> Self {
        Self::builder(event, WriteRelays::Routed)
    }
}

impl From<Event> for PublicationInput {
    fn from(event: Event) -> Self {
        Self::signed(event, WriteRelays::Routed)
    }
}

/// The app's signed or unsigned event payload for a publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventInput {
    Builder(EventBuilder),
    Signed(Event),
}

impl EventInput {
    /// Returns the Nostr kind independent of whether the event is signed.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Builder(builder) => builder.kind,
            Self::Signed(event) => event.kind,
        }
    }

    /// Returns the source tags independent of whether the event is signed.
    pub fn tags(&self) -> &Tags {
        match self {
            Self::Builder(builder) => &builder.tags,
            Self::Signed(event) => &event.tags,
        }
    }
}

/// A complete Events-owned target plus its only justified relay information.
/// Multiple factual occurrences intentionally do not choose a preferred relay;
/// callers may supply one explicit hint instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedEventReference {
    event: Event,
    relay_hint: Option<RelayUrl>,
}

impl AcceptedEventReference {
    /// Builds a reference from one Events-owned record.
    ///
    /// When the record has exactly one occurrence, that relay becomes the hint.
    pub fn from_record(record: &EventRecord) -> Self {
        let occurrences = record.occurrences();
        Self {
            event: record.event().clone(),
            relay_hint: (occurrences.len() == 1).then(|| {
                occurrences
                    .iter()
                    .next()
                    .expect("one occurrence has one relay")
                    .clone()
            }),
        }
    }

    /// Overrides the relay hint used in protocol tags.
    ///
    /// # Arguments
    ///
    /// * `relay` - The relay that should be encoded with this reference.
    pub fn with_relay_hint(mut self, relay: RelayUrl) -> Self {
        self.relay_hint = Some(relay);
        self
    }

    /// Returns the referenced signed event.
    pub fn event(&self) -> &Event {
        &self.event
    }

    /// Returns the optional protocol relay hint.
    pub fn relay_hint(&self) -> Option<&RelayUrl> {
        self.relay_hint.as_ref()
    }

    fn coordinate(&self) -> Option<String> {
        if self.event.kind.is_replaceable() {
            Some(format!(
                "{}:{}:",
                self.event.kind.as_u16(),
                self.event.pubkey.to_hex()
            ))
        } else if self.event.kind.is_addressable() {
            self.event
                .tags
                .iter()
                .find_map(|tag| {
                    let row = tag.as_slice();
                    (row.first().is_some_and(|name| name == "d"))
                        .then(|| row.get(1))
                        .flatten()
                        .filter(|identifier| !identifier.is_empty())
                })
                .map(|identifier| {
                    format!(
                        "{}:{}:{identifier}",
                        self.event.kind.as_u16(),
                        self.event.pubkey.to_hex()
                    )
                })
        } else {
            None
        }
    }

    fn relay_or_empty(&self) -> String {
        self.relay_hint
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    fn required_relay(&self) -> Result<&RelayUrl, ConstructionError> {
        self.relay_hint
            .as_ref()
            .ok_or(ConstructionError::MissingRelayHint)
    }
}

/// Optional NIP-10 marker applied to a typed event reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadMarker {
    Root,
    Reply,
}

impl ThreadMarker {
    fn as_str(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Reply => "reply",
        }
    }
}

/// The single tagging input surface for ordinary `nostr::EventBuilder` values.
/// Protocol crates may implement this trait for their own pure values.
pub trait TagValue {
    /// Converts this typed value into the Nostr tags it represents.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError>;
}

impl TagValue for Tag {
    /// Uses this tag unchanged.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        Ok(vec![self])
    }
}

impl TagValue for PublicKey {
    /// Encodes this key as a `p` tag.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        Ok(vec![tag(["p".to_owned(), self.to_hex()])])
    }
}

/// A full target reference optionally marked for a NIP-10 thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventReference {
    target: AcceptedEventReference,
    marker: Option<ThreadMarker>,
}

impl EventReference {
    /// Creates an unmarked reference to an accepted event.
    ///
    /// # Arguments
    ///
    /// * `target` - The Events-owned event and optional relay hint to encode.
    pub fn new(target: AcceptedEventReference) -> Self {
        Self {
            target,
            marker: None,
        }
    }

    /// Creates a NIP-10 root or reply reference to an accepted event.
    ///
    /// # Arguments
    ///
    /// * `target` - The Events-owned event and optional relay hint to encode.
    /// * `marker` - Whether the target is the thread root or reply parent.
    pub fn marked(target: AcceptedEventReference, marker: ThreadMarker) -> Self {
        Self {
            target,
            marker: Some(marker),
        }
    }
}

impl TagValue for EventReference {
    /// Encodes the event, author, and replaceable-coordinate tags for this reference.
    fn tags(self) -> Result<Vec<Tag>, ConstructionError> {
        let target = self.target;
        let relay = target.relay_or_empty();
        let mut event = vec!["e".to_owned(), target.event.id.to_string(), relay.clone()];
        if let Some(marker) = self.marker {
            event.push(marker.as_str().to_owned());
            event.push(target.event.pubkey.to_hex());
        }
        let mut tags = vec![
            tag(event),
            tag(["p".to_owned(), target.event.pubkey.to_hex()]),
        ];
        if let Some(coordinate) = target.coordinate() {
            tags.push(tag(["a".to_owned(), coordinate, relay]));
        }
        Ok(tags)
    }
}

/// Extension methods that keep `nostr::EventBuilder` as the sole builder
/// representation through protocol construction, Accounts and Publications.
pub trait EventBuilderExt: Sized {
    /// Adds all tags represented by a typed value to this event builder.
    ///
    /// # Arguments
    ///
    /// * `value` - The typed protocol value to encode as tags.
    fn tag_value(self, value: impl TagValue) -> Result<Self, ConstructionError>;
}

impl EventBuilderExt for EventBuilder {
    /// Adds the value's generated tags to this builder.
    fn tag_value(self, value: impl TagValue) -> Result<Self, ConstructionError> {
        Ok(self.tags(value.tags()?))
    }
}

/// Explains why construction of protocol tags or a derived event failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstructionError {
    MissingRelayHint,
    MissingCommentRoot,
    InvalidTag,
    Codec(String),
}

fn tag(values: impl IntoIterator<Item = String>) -> Tag {
    Tag::parse(values).expect("Fava constructs valid string tag rows")
}

fn marked_event_tag(target: &AcceptedEventReference, marker: ThreadMarker) -> Tag {
    tag([
        "e".to_owned(),
        target.event.id.to_string(),
        target.relay_or_empty(),
        marker.as_str().to_owned(),
        target.event.pubkey.to_hex(),
    ])
}

fn comment_event_tag(target: &AcceptedEventReference, upper: bool) -> Tag {
    tag([
        if upper { "E" } else { "e" }.to_owned(),
        target.event.id.to_string(),
        target.relay_or_empty(),
        target.event.pubkey.to_hex(),
    ])
}

fn comment_coordinate_tag(
    target: &AcceptedEventReference,
    upper: bool,
) -> Result<Tag, ConstructionError> {
    let coordinate = target
        .coordinate()
        .ok_or(ConstructionError::MissingCommentRoot)?;
    Ok(tag([
        if upper { "A" } else { "a" }.to_owned(),
        coordinate,
        target.relay_or_empty(),
    ]))
}

fn comment_kind_tag(kind: Kind, upper: bool) -> Tag {
    tag([
        if upper { "K" } else { "k" }.to_owned(),
        kind.as_u16().to_string(),
    ])
}

fn comment_author_tag(target: &AcceptedEventReference, upper: bool) -> Tag {
    tag([
        if upper { "P" } else { "p" }.to_owned(),
        target.event.pubkey.to_hex(),
        target.relay_or_empty(),
    ])
}

/// Construct a reply with all thread facts derived from one Events-owned target.
/// Callers only set content on the returned ordinary builder.
pub fn reply(target: &AcceptedEventReference) -> Result<EventBuilder, ConstructionError> {
    if target.event.kind == Kind::TextNote {
        return text_reply(target);
    }
    comment_reply(target)
}

fn text_reply(target: &AcceptedEventReference) -> Result<EventBuilder, ConstructionError> {
    let root = target.event.tags.iter().find(|tag| {
        let row = tag.as_slice();
        row.first().is_some_and(|name| name == "e")
            && row.get(3).is_some_and(|marker| marker == "root")
    });
    let mut builder = EventBuilder::new(Kind::TextNote, "");
    if let Some(root) = root {
        builder = builder.tag(root.clone());
        if root
            .as_slice()
            .get(1)
            .is_none_or(|id| id != &target.event.id.to_string())
        {
            builder = builder.tag(marked_event_tag(target, ThreadMarker::Reply));
        }
    } else {
        builder = builder.tag(marked_event_tag(target, ThreadMarker::Root));
    }
    let mut carries_author = false;
    for tag in target
        .event
        .tags
        .iter()
        .filter(|tag| tag.as_slice().first().is_some_and(|name| name == "p"))
    {
        carries_author |= tag
            .as_slice()
            .get(1)
            .is_some_and(|key| key == &target.event.pubkey.to_hex());
        builder = builder.tag(tag.clone());
    }
    if !carries_author {
        builder = builder.tag_value(target.event.pubkey)?;
    }
    Ok(builder)
}

fn comment_reply(target: &AcceptedEventReference) -> Result<EventBuilder, ConstructionError> {
    let mut builder = EventBuilder::new(Kind::Custom(1111), "");
    if target.event.kind == Kind::Custom(1111) {
        let root_tags: Vec<_> = target
            .event
            .tags
            .iter()
            .filter(|tag| {
                matches!(
                    tag.as_slice().first().map(String::as_str),
                    Some("A" | "E" | "I" | "K" | "P")
                )
            })
            .cloned()
            .collect();
        if !root_tags.iter().any(|tag| {
            matches!(
                tag.as_slice().first().map(String::as_str),
                Some("A" | "E" | "I")
            )
        }) || !root_tags
            .iter()
            .any(|tag| tag.as_slice().first().is_some_and(|name| name == "K"))
        {
            return Err(ConstructionError::MissingCommentRoot);
        }
        for tag in root_tags {
            builder = builder.tag_value(tag)?;
        }
    } else if target.coordinate().is_some() {
        builder = builder.tag_value(comment_coordinate_tag(target, true)?)?;
        builder = builder.tag_value(comment_kind_tag(target.event.kind, true))?;
        builder = builder.tag_value(comment_author_tag(target, true))?;
    } else {
        builder = builder.tag_value(comment_event_tag(target, true))?;
        builder = builder.tag_value(comment_kind_tag(target.event.kind, true))?;
        builder = builder.tag_value(comment_author_tag(target, true))?;
    }
    if target.coordinate().is_some() {
        builder = builder.tag_value(comment_coordinate_tag(target, false)?)?;
    }
    builder = builder.tag_value(comment_event_tag(target, false))?;
    builder = builder.tag_value(comment_kind_tag(target.event.kind, false))?;
    builder.tag_value(comment_author_tag(target, false))
}

/// Construct a NIP-18 repost from one complete target. A repost's mandatory
/// fetch hint must come from that target; routing is never consulted.
pub fn repost(target: &AcceptedEventReference) -> Result<EventBuilder, ConstructionError> {
    let relay = target.required_relay()?.to_string();
    let protected = target
        .event
        .tags
        .iter()
        .any(|tag| tag.as_slice().first().is_some_and(|name| name == "-"));
    let content = if protected {
        String::new()
    } else {
        serde_json::to_string(&target.event)
            .map_err(codec)
            .map_err(|error| ConstructionError::Codec(error.to_string()))?
    };
    let kind = if target.event.kind == Kind::TextNote {
        Kind::Custom(6)
    } else {
        Kind::Custom(16)
    };
    let mut builder = EventBuilder::new(kind, content)
        .tag(tag([
            "e".to_owned(),
            target.event.id.to_string(),
            relay.clone(),
        ]))
        .tag(tag(["p".to_owned(), target.event.pubkey.to_hex()]));
    if kind == Kind::Custom(16) {
        builder = builder.tag(tag([
            "k".to_owned(),
            target.event.kind.as_u16().to_string(),
        ]));
        if let Some(coordinate) = target.coordinate() {
            builder = builder.tag(tag(["a".to_owned(), coordinate, relay]));
        }
    }
    Ok(builder)
}

/// Immutable routing facts fixed with one accepted routed publication. The
/// complete source tags stay available for Router-specific references and
/// hints; recipients are the normalized `p`-tag public keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedPublicationDescription {
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    recipients: BTreeSet<PublicKey>,
}

impl RoutedPublicationDescription {
    /// Returns the author fixed when this routed publication was accepted.
    pub fn author(&self) -> PublicKey {
        self.author
    }

    /// Returns the event kind fixed for routing.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Returns the complete source tags available to router policies.
    pub fn tags(&self) -> &Tags {
        &self.tags
    }

    /// Returns normalized recipient public keys from `p` tags.
    pub fn recipients(&self) -> &BTreeSet<PublicKey> {
        &self.recipients
    }
}

/// Explicit destinations are closed; routed work deliberately remains open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteRelays {
    Routed,
    To(BTreeSet<RelayUrl>),
}

impl WriteRelays {
    /// Creates a closed, deduplicated set of explicit relay destinations.
    ///
    /// # Arguments
    ///
    /// * `relays` - Every destination that must receive the publication.
    pub fn to(relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self::To(relays.into_iter().collect())
    }
}

/// The local materialization lifecycle before and through Events acceptance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterializationState {
    WaitingForSigner,
    Signing,
    AwaitingEventAcceptance { event: Event },
    Accepted { event_id: EventId },
    SigningRefused,
    EventRefused,
    EventAcceptanceFailed,
}

impl MaterializationState {
    /// Returns the candidate or accepted event id when one exists.
    pub fn event_id(&self) -> Option<EventId> {
        match self {
            Self::AwaitingEventAcceptance { event } => Some(event.id),
            Self::Accepted { event_id } => Some(*event_id),
            _ => None,
        }
    }
}

/// The durable result for delivery of one exact event to one relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryState {
    Waiting,
    Accepted,
    Refused,
    Stopped,
}

impl DeliveryState {
    fn terminal(self) -> bool {
        matches!(self, Self::Accepted | Self::Refused | Self::Stopped)
    }
}

/// A durable relay acquisition. It deliberately has no event identity: an
/// unsigned publication may learn destinations before Events accepts its one
/// immutable event.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AcquiredDestination {
    relay: RelayUrl,
}

impl AcquiredDestination {
    /// Records one selected relay. Router-policy metadata is not publication state.
    pub fn new(relay: RelayUrl) -> Self {
        Self { relay }
    }

    /// Returns the selected relay.
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
}

/// The durable state of delivery to one relay for one exact event id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    relay: RelayUrl,
    event_id: EventId,
    state: DeliveryState,
}

impl Delivery {
    /// Returns the delivery's relay.
    pub fn relay(&self) -> &RelayUrl {
        &self.relay
    }
    /// Returns the exact accepted event id being delivered.
    pub fn event_id(&self) -> EventId {
        self.event_id
    }
    /// Returns the current durable delivery result.
    pub fn state(&self) -> DeliveryState {
        self.state
    }
}

/// Complete durable state of one publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationState {
    id: PublicationId,
    author: PublicKey,
    input: EventInput,
    write_relays: WriteRelays,
    pending_projection: bool,
    candidate: Option<Event>,
    materialization: MaterializationState,
    destinations: BTreeMap<RelayUrl, AcquiredDestination>,
    deliveries: BTreeMap<RelayUrl, Delivery>,
}

/// The locally visible, unverified half of an accepted publication.  This is
/// intentionally not an `EventRecord`: Events remains the only owner of
/// verified event truth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingProjection {
    publication_id: PublicationId,
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    content: String,
    created_at: Option<Timestamp>,
    event_id: Option<EventId>,
}

impl PendingProjection {
    /// Returns the durable publication identity that owns this projection.
    pub fn publication_id(&self) -> PublicationId {
        self.publication_id
    }
    /// Returns the selected author for the pending intent.
    pub fn author(&self) -> PublicKey {
        self.author
    }
    /// Returns the pending event kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }
    /// Returns the pending event tags.
    pub fn tags(&self) -> &Tags {
        &self.tags
    }
    /// Returns the pending event content.
    pub fn content(&self) -> &str {
        &self.content
    }
    /// Returns the requested timestamp when the input supplied one.
    pub fn created_at(&self) -> Option<Timestamp> {
        self.created_at
    }
    /// Returns the candidate event id after signing has produced one.
    pub fn event_id(&self) -> Option<EventId> {
        self.event_id
    }
}

impl PublicationState {
    /// Returns this publication's durable identity.
    pub fn id(&self) -> PublicationId {
        self.id
    }
    /// Returns the account selected as the publication author.
    pub fn author(&self) -> PublicKey {
        self.author
    }
    /// Returns the signed event or unsigned builder supplied by the app.
    pub fn input(&self) -> &EventInput {
        &self.input
    }
    /// Returns the fixed explicit or routed destination policy.
    pub fn write_relays(&self) -> &WriteRelays {
        &self.write_relays
    }
    /// Reports whether this publication contributes a local pending projection.
    pub fn pending_projection(&self) -> bool {
        self.pending_projection
    }
    /// Returns the materialization lifecycle before and through acceptance.
    pub fn materialization(&self) -> &MaterializationState {
        &self.materialization
    }
    /// Iterates durable delivery records by relay.
    pub fn deliveries(&self) -> impl Iterator<Item = &Delivery> {
        self.deliveries.values()
    }

    /// Iterates every durably acquired relay destination.
    pub fn destinations(&self) -> impl Iterator<Item = &AcquiredDestination> {
        self.destinations.values()
    }

    /// The immutable discovery description for implicit delivery. Explicit
    /// publications do not create a Route and therefore expose no description.
    pub fn routed_description(&self) -> Option<RoutedPublicationDescription> {
        matches!(self.write_relays, WriteRelays::Routed).then(|| {
            let tags = self.input.tags().clone();
            RoutedPublicationDescription {
                author: self.author,
                kind: self.input.kind(),
                recipients: tags
                    .iter()
                    .filter_map(|tag| {
                        let values = tag.as_slice();
                        (values.first().is_some_and(|name| name == "p"))
                            .then(|| values.get(1))
                            .flatten()
                            .and_then(|value| PublicKey::parse(value).ok())
                    })
                    .collect(),
                tags,
            }
        })
    }

    /// Returns the local pending projection while this intent remains visible.
    pub fn pending_projection_data(&self) -> Option<PendingProjection> {
        if !self.pending_projection {
            return None;
        }
        let (kind, tags, content, created_at) = match &self.input {
            EventInput::Builder(builder) => (
                builder.kind,
                builder.tags.clone(),
                builder.content.clone(),
                builder.created_at,
            ),
            EventInput::Signed(event) => (
                event.kind,
                event.tags.clone(),
                event.content.clone(),
                Some(event.created_at),
            ),
        };
        Some(PendingProjection {
            publication_id: self.id,
            author: self.author,
            kind,
            tags,
            content,
            created_at,
            event_id: self.candidate.as_ref().map(|event| event.id),
        })
    }

    /// True only for a closed destination set whose materialization has ended
    /// or whose exact deliveries are all terminal.
    pub fn is_terminal(&self) -> bool {
        let WriteRelays::To(destinations) = &self.write_relays else {
            return false;
        };
        match self.materialization {
            MaterializationState::SigningRefused
            | MaterializationState::EventRefused
            | MaterializationState::EventAcceptanceFailed => true,
            MaterializationState::Accepted { event_id } => destinations.iter().all(|relay| {
                self.deliveries.get(relay).is_some_and(|delivery| {
                    delivery.event_id == event_id && delivery.state.terminal()
                })
            }),
            _ => false,
        }
    }

    /// Stronger than terminality: a non-empty explicit set all accepted the
    /// exact materialized event.
    pub fn all_destinations_accepted(&self) -> bool {
        let WriteRelays::To(destinations) = &self.write_relays else {
            return false;
        };
        let MaterializationState::Accepted { event_id } = self.materialization else {
            return false;
        };
        !destinations.is_empty()
            && destinations.iter().all(|relay| {
                self.deliveries.get(relay).is_some_and(|delivery| {
                    delivery.event_id == event_id && delivery.state == DeliveryState::Accepted
                })
            })
    }
}

/// Reports whether Publications can still provide a complete running level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicationsCondition {
    Running,
    Failed(StoreFailure),
    Closed,
}

/// An immutable complete level of retained publication state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationsSnapshot {
    revision: u64,
    condition: PublicationsCondition,
    publications: Arc<BTreeMap<PublicationId, PublicationState>>,
}

impl PublicationsSnapshot {
    /// Returns the revision for this complete owner level.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Returns whether the Publications owner is running or failed.
    pub fn condition(&self) -> &PublicationsCondition {
        &self.condition
    }
    /// Looks up the state of one durable publication.
    ///
    /// # Arguments
    ///
    /// * `id` - The publication identity to find.
    pub fn publication(&self, id: PublicationId) -> Option<&PublicationState> {
        self.publications.get(&id)
    }
    /// Iterates every retained publication state.
    pub fn publications(&self) -> impl Iterator<Item = &PublicationState> {
        self.publications.values()
    }

    #[cfg(test)]
    fn test_pending_sends(&self) -> Vec<TestSendDemand> {
        if !matches!(self.condition, PublicationsCondition::Running) {
            return Vec::new();
        }
        self.publications
            .values()
            .flat_map(|publication| {
                let MaterializationState::Accepted { event_id } = publication.materialization
                else {
                    return Vec::new();
                };
                let Some(event) = publication.candidate.clone() else {
                    return Vec::new();
                };
                publication
                    .deliveries
                    .values()
                    .filter(|delivery| {
                        delivery.event_id == event_id && delivery.state == DeliveryState::Waiting
                    })
                    .map(move |delivery| TestSendDemand {
                        relay: delivery.relay.clone(),
                        event: event.clone(),
                    })
                    .collect()
            })
            .collect()
    }
}

#[cfg(test)]
struct TestSendDemand {
    relay: RelayUrl,
    event: Event,
}

#[cfg(test)]
impl TestSendDemand {
    fn event(&self) -> &Event {
        &self.event
    }
}

/// An opaque failure reported by the publication persistence boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    /// Wraps a persistence diagnostic as a store failure.
    ///
    /// # Arguments
    ///
    /// * `message` - The durable store's diagnostic text.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// Physical persistence outcome.  `Aborted` is usable only for initial
/// acceptance; any later failed transition fails the Publications owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreCommit {
    Committed,
    Aborted,
    Indeterminate(StoreFailure),
}

/// The storage boundary.  `next` is a complete replacement made by
/// Publications; stores do not interpret publication transitions.
///
/// Publications serializes calls to this synchronous boundary with its native
/// transition lock. Implementations must not synchronously reenter the same
/// Publications owner or invoke its observers from `read` or `commit`.
pub trait PublicationStore: Clone + Send + Sync + 'static {
    /// Reads the complete persisted publication owner state.
    fn read(&self) -> Result<PublicationStoreState, StoreFailure>;
    /// Conditionally persists the complete next owner state.
    ///
    /// # Arguments
    ///
    /// * `next` - The opaque full state chosen by Publications.
    fn commit(&self, next: PublicationStoreState) -> StoreCommit;
}

/// The complete opaque value read from and committed to a PublicationStore.
#[derive(Debug, Clone, Default)]
pub struct PublicationStoreState {
    revision: u64,
    publications: BTreeMap<PublicationId, PublicationState>,
}

impl PublicationStoreState {
    fn snapshot(&self, condition: PublicationsCondition) -> PublicationsSnapshot {
        PublicationsSnapshot {
            revision: self.revision,
            condition,
            publications: Arc::new(self.publications.clone()),
        }
    }
}

/// Volatile fixture-only PublicationStore.  A queued outcome lets tests prove
/// aborted and indeterminate behavior without pretending this is production.
#[derive(Clone, Default)]
pub struct MemoryPublicationStore {
    state: Arc<Mutex<PublicationStoreState>>,
    outcomes: Arc<Mutex<VecDeque<StoreCommit>>>,
}

impl MemoryPublicationStore {
    /// Creates an empty volatile store suitable for tests and examples.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_publications::MemoryPublicationStore;
    ///
    /// let _store = MemoryPublicationStore::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }
    /// Queues the outcome returned by the next commit.
    ///
    /// # Arguments
    ///
    /// * `outcome` - The result the next commit should report.
    pub fn push_outcome(&self, outcome: StoreCommit) {
        self.outcomes
            .lock()
            .expect("memory publication store poisoned")
            .push_back(outcome);
    }
}

impl PublicationStore for MemoryPublicationStore {
    /// Returns the volatile complete state.
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        Ok(self
            .state
            .lock()
            .expect("memory publication store poisoned")
            .clone())
    }

    /// Replaces the volatile state when the queued outcome commits.
    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        let outcome = self
            .outcomes
            .lock()
            .expect("memory publication store poisoned")
            .pop_front();
        match outcome.unwrap_or(StoreCommit::Committed) {
            StoreCommit::Committed => {
                *self
                    .state
                    .lock()
                    .expect("memory publication store poisoned") = next;
                StoreCommit::Committed
            }
            other => other,
        }
    }
}

struct Inner<P: PublicationStore, S: EventStore, C: Clock> {
    store: P,
    accounts: Accounts,
    events: Events<S, C>,
    state: Mutex<PublicationStoreState>,
    condition: Mutex<PublicationsCondition>,
    signal: watch::Sender<u64>,
    transition: Mutex<()>,
    signing: Mutex<BTreeMap<PublicationId, SigningRequest>>,
    relays: Mutex<Option<Relays>>,
    sends: Mutex<BTreeMap<(PublicationId, RelayUrl), PublicationSend>>,
    routing: Mutex<Option<Routing>>,
    routes: Mutex<BTreeMap<PublicationId, Route>>,
    observer_shutdown: watch::Sender<bool>,
    tasks: TaskTracker,
    #[cfg(test)]
    admission_commit_pause: Mutex<Option<AdmissionCommitPause>>,
}

enum PublicationSend {
    Active(RelaySend),
    Final(fava_live::Live<RelaySendState>),
}

impl PublicationSend {
    fn snapshot(&self) -> Arc<RelaySendState> {
        match self {
            Self::Active(send) => send.snapshot(),
            Self::Final(result) => result.snapshot(),
        }
    }
}

#[cfg(test)]
struct AdmissionCommitPause {
    entered: std::sync::mpsc::Sender<bool>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl<P: PublicationStore, S: EventStore, C: Clock> Drop for Inner<P, S, C> {
    fn drop(&mut self) {
        self.observer_shutdown.send_replace(true);
        self.tasks.close();
    }
}

/// The sole owner of accepted publication intent and delivery progress.
#[derive(Clone)]
pub struct Publications<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    inner: Arc<Inner<P, S, C>>,
}

impl<P: PublicationStore, S: EventStore> Publications<P, S, SystemClock> {
    /// Creates Publications using the system clock.
    ///
    /// # Arguments
    ///
    /// * `store` - The complete-state persistence owner.
    /// * `accounts` - The account and signer owner.
    /// * `events` - The sole event-acceptance owner.
    pub fn new(
        store: P,
        accounts: Accounts,
        events: Events<S, SystemClock>,
    ) -> Result<Self, StoreFailure> {
        Self::with_clock(store, accounts, events)
    }
}

impl<P: PublicationStore, S: EventStore, C: Clock> Publications<P, S, C> {
    /// Creates Publications with an explicit clock implementation.
    ///
    /// # Arguments
    ///
    /// * `store` - The complete-state persistence owner.
    /// * `accounts` - The account and signer owner.
    /// * `events` - The sole event-acceptance owner and clock source.
    pub fn with_clock(
        store: P,
        accounts: Accounts,
        events: Events<S, C>,
    ) -> Result<Self, StoreFailure> {
        let state = store.read()?;
        let (signal, _) = watch::channel(state.revision);
        let (observer_shutdown, _) = watch::channel(false);
        let publications = Self {
            inner: Arc::new(Inner {
                store,
                accounts,
                events,
                state: Mutex::new(state),
                condition: Mutex::new(PublicationsCondition::Running),
                signal,
                transition: Mutex::new(()),
                signing: Mutex::new(BTreeMap::new()),
                relays: Mutex::new(None),
                sends: Mutex::new(BTreeMap::new()),
                routing: Mutex::new(None),
                routes: Mutex::new(BTreeMap::new()),
                observer_shutdown,
                tasks: TaskTracker::new(),
                #[cfg(test)]
                admission_commit_pause: Mutex::new(None),
            }),
        };
        publications.start_progress_observer();
        Ok(publications)
    }

    /// Returns the complete current Publications level.
    pub fn current(&self) -> PublicationsSnapshot {
        let condition = self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let state = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        state.snapshot(condition)
    }

    /// Subscribes to changes; reread `current` after each wake.
    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.inner.signal.subscribe()
    }

    /// Stops admission immediately, preserving durable intent and any Failed
    /// fact. Await the returned future for observer and started signing-job
    /// teardown. Owner/Publication/store clones still retain storage afterward.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<P, S, C> {
        let (routing, routes, relays, sends, signing) = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            let mut condition = self
                .inner
                .condition
                .lock()
                .expect("Publications lock poisoned");
            if matches!(*condition, PublicationsCondition::Running) {
                *condition = PublicationsCondition::Closed;
            }
            let routing = self
                .inner
                .routing
                .lock()
                .expect("Publications lock poisoned")
                .take();
            let routes = std::mem::take(
                &mut *self
                    .inner
                    .routes
                    .lock()
                    .expect("Publications lock poisoned"),
            );
            let relays = self
                .inner
                .relays
                .lock()
                .expect("Publications lock poisoned")
                .take();
            let sends = std::mem::take(
                &mut *self
                    .inner
                    .sends
                    .lock()
                    .expect("Publications send lock poisoned"),
            );
            let signing = std::mem::take(
                &mut *self
                    .inner
                    .signing
                    .lock()
                    .expect("Publications signing lock poisoned"),
            );
            (routing, routes, relays, sends, signing)
        };
        self.inner.observer_shutdown.send_replace(true);
        drop(routing);
        drop(routes);
        drop(sends);
        drop(signing);
        drop(relays);
        self.inner.tasks.close();
        self.notify_changed(true);
        let tasks = self.inner.tasks.clone();
        async move { tasks.wait().await }
    }

    /// Installs the relay resource owner used directly by publications.
    /// Existing durable waiting deliveries start without an application worker.
    pub fn install_relays(&self, relays: Relays) {
        let previous = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            self.inner
                .relays
                .lock()
                .expect("Publications lock poisoned")
                .replace(relays)
        };
        drop(previous);
        let ids = self
            .current()
            .publications()
            .map(PublicationState::id)
            .collect::<Vec<_>>();
        for id in ids {
            self.ensure_sends(id);
        }
    }

    /// Install the sole implicit-destination policy. Existing and later
    /// routed publications retain one route identity through this owner.
    pub fn install_routing(&self, routing: Routing) {
        let retired = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            let mut installed = self
                .inner
                .routing
                .lock()
                .expect("Publications lock poisoned");
            installed.replace(routing)
        };
        drop(retired);
        let publications: Vec<_> = self
            .current()
            .publications()
            .filter_map(|publication| {
                publication
                    .routed_description()
                    .map(|description| (publication.id(), description))
            })
            .collect();
        for (id, description) in publications {
            self.install_route(id, &description);
        }
    }

    /// Returns a retained handle for one publication identity.
    ///
    /// # Arguments
    ///
    /// * `id` - The durable publication identity to observe.
    pub fn publication(&self, id: PublicationId) -> Publication<P, S, C> {
        Publication {
            publications: self.clone(),
            id,
            receiver: Arc::new(tokio::sync::Mutex::new(self.subscribe_changes())),
        }
    }

    fn route(&self, id: PublicationId) -> Option<Route> {
        self.inner
            .routes
            .lock()
            .expect("Publications lock poisoned")
            .get(&id)
            .cloned()
    }

    /// Accepts a new publication using the current account when signing is needed.
    ///
    /// # Arguments
    ///
    /// * `input` - The event input and destination policy to retain.
    pub fn publish(&self, input: PublicationInput) -> Result<Publication<P, S, C>, PublishError> {
        self.publish_as(input, None)
    }

    /// Accepts a new publication with an optional one-call author override.
    ///
    /// # Arguments
    ///
    /// * `input` - The event input and destination policy to retain.
    /// * `selected_account` - The signer key for this input, if it is unsigned.
    pub fn publish_as(
        &self,
        input: PublicationInput,
        selected_account: Option<PublicKey>,
    ) -> Result<Publication<P, S, C>, PublishError> {
        let id = PublicationId::new();
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        match self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone()
        {
            PublicationsCondition::Running => {}
            PublicationsCondition::Failed(error) => return Err(PublishError::Failed { id, error }),
            PublicationsCondition::Closed => return Err(PublishError::Closed { id }),
        }
        let accounts = self.inner.accounts.snapshot();
        let author = match &input.event {
            EventInput::Signed(event) => event.pubkey,
            EventInput::Builder(_) => {
                let author = selected_account
                    .or(accounts.current())
                    .ok_or(PublishError::NoCurrentAccount { id })?;
                if accounts
                    .account(author)
                    .and_then(|account| account.signer_availability())
                    .is_none()
                {
                    return Err(PublishError::NoSigner {
                        id,
                        account: author,
                    });
                }
                author
            }
        };
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let destinations = match &input.write_relays {
            WriteRelays::Routed => BTreeMap::new(),
            WriteRelays::To(relays) => relays
                .iter()
                .map(|relay| {
                    (
                        relay.clone(),
                        AcquiredDestination {
                            relay: relay.clone(),
                        },
                    )
                })
                .collect(),
        };
        let materialization = match &input.event {
            EventInput::Builder(_) => MaterializationState::WaitingForSigner,
            EventInput::Signed(event) => MaterializationState::AwaitingEventAcceptance {
                event: event.clone(),
            },
        };
        next.revision += 1;
        next.publications.insert(
            id,
            PublicationState {
                id,
                author,
                input: input.event,
                write_relays: input.write_relays,
                pending_projection: true,
                candidate: match &materialization {
                    MaterializationState::AwaitingEventAcceptance { event } => Some(event.clone()),
                    _ => None,
                },
                materialization,
                destinations,
                deliveries: BTreeMap::new(),
            },
        );
        let routed_description = next
            .publications
            .get(&id)
            .and_then(PublicationState::routed_description);
        let (result, changed) = match self.inner.store.commit(next.clone()) {
            StoreCommit::Committed => {
                #[cfg(test)]
                self.pause_after_successful_admission_commit();
                *self.inner.state.lock().expect("Publications lock poisoned") = next;
                (Ok(()), true)
            }
            StoreCommit::Aborted => (Err(PublishError::Aborted { id }), false),
            StoreCommit::Indeterminate(error) => {
                let changed = self.fail_locked(error.clone());
                (Err(PublishError::Indeterminate { id, error }), changed)
            }
        };
        drop(_transition);
        self.notify_changed(changed);
        if result.is_ok()
            && let Some(description) = routed_description
        {
            self.install_route(id, &description);
        }
        result.map(|()| self.publication(id))
    }

    #[cfg(test)]
    fn pause_after_successful_admission_commit(&self) {
        let pause = self
            .inner
            .admission_commit_pause
            .lock()
            .expect("Publications lock poisoned")
            .take();
        let Some(pause) = pause else {
            return;
        };
        let serialization_held = self.inner.transition.try_lock().is_err();
        pause.entered.send(serialization_held).unwrap();
        pause
            .release
            .lock()
            .expect("Publications lock poisoned")
            .recv()
            .unwrap();
    }

    #[cfg(test)]
    fn pause_after_next_successful_admission_commit(&self, pause: AdmissionCommitPause) {
        *self
            .inner
            .admission_commit_pause
            .lock()
            .expect("Publications lock poisoned") = Some(pause);
    }

    /// Consume current Accounts availability once.  It never signs a supplied
    /// event and it never retries a materialization ending.
    pub fn advance_signing(&self) {
        let ids: Vec<_> = self
            .current()
            .publications()
            .filter(|publication| {
                matches!(
                    publication.materialization,
                    MaterializationState::WaitingForSigner | MaterializationState::Signing
                )
            })
            .map(PublicationState::id)
            .collect();
        for id in ids {
            self.sign_one(id);
        }
    }

    /// Drive the independent Events handoff.  The event may already be present
    /// after a crash; that is the intentional overlap/recovery path.
    pub fn advance_event_acceptance(&self) {
        let ids: Vec<_> = self
            .current()
            .publications()
            .filter(|publication| {
                matches!(
                    publication.materialization,
                    MaterializationState::AwaitingEventAcceptance { .. }
                )
            })
            .map(PublicationState::id)
            .collect();
        for id in ids {
            self.accept_one(id);
        }
    }

    fn record_relay_outcome(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        event_id: EventId,
        outcome: &RelaySendPhase,
    ) -> Result<(), ProgressError> {
        let state = match outcome {
            RelaySendPhase::Accepted { .. } => DeliveryState::Accepted,
            RelaySendPhase::Refused { .. } => DeliveryState::Refused,
            RelaySendPhase::Ended(RelaySendEnd::Released) => return Ok(()),
            RelaySendPhase::Ended(_) => DeliveryState::Stopped,
            _ => return Ok(()),
        };
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        self.ensure_running()?;
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(publication) = next.publications.get_mut(&id) else {
            return Err(ProgressError::UnknownPublication(id));
        };
        let Some(delivery) = publication.deliveries.get_mut(&relay) else {
            return Err(ProgressError::WrongDelivery);
        };
        if delivery.event_id != event_id {
            return Err(ProgressError::WrongDelivery);
        }
        if delivery.state == state {
            return Ok(());
        }
        delivery.state = state;
        let (result, changed) = self.commit_progress(next);
        drop(_transition);
        self.notify_changed(changed);
        result
    }

    /// Unit-test-only state injection for persistence transition coverage. The
    /// production API accepts relay-owned outcomes exclusively.
    #[cfg(test)]
    fn inject_delivery_for_test(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        event_id: EventId,
        state: DeliveryState,
    ) -> Result<(), ProgressError> {
        if state != DeliveryState::Waiting {
            let phase = match state {
                DeliveryState::Accepted => RelaySendPhase::Accepted { message: None },
                DeliveryState::Refused => RelaySendPhase::Refused { message: None },
                DeliveryState::Stopped => RelaySendPhase::Ended(RelaySendEnd::Unconfirmed {
                    reason: "test-injected terminal outcome".into(),
                }),
                DeliveryState::Waiting => unreachable!(),
            };
            return self.record_relay_outcome(id, relay, event_id, &phase);
        }
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        self.ensure_running()?;
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(delivery) = next
            .publications
            .get_mut(&id)
            .and_then(|publication| publication.deliveries.get_mut(&relay))
        else {
            return Err(ProgressError::WrongDelivery);
        };
        if delivery.event_id != event_id {
            return Err(ProgressError::WrongDelivery);
        }
        if delivery.state == state {
            return Ok(());
        }
        delivery.state = state;
        let (result, changed) = self.commit_progress(next);
        drop(_transition);
        self.notify_changed(changed);
        result
    }

    fn ensure_sends(&self, id: PublicationId) {
        let Some(relays) = self
            .inner
            .relays
            .lock()
            .expect("Publications lock poisoned")
            .clone()
        else {
            return;
        };
        let Some((event, destinations)) = self.current().publication(id).and_then(|publication| {
            let MaterializationState::Accepted { event_id } = publication.materialization else {
                return None;
            };
            let event = publication.candidate.clone()?;
            (event.id == event_id).then(|| {
                let destinations = publication
                    .deliveries
                    .values()
                    .filter(|delivery| delivery.state == DeliveryState::Waiting)
                    .map(|delivery| delivery.relay.clone())
                    .collect::<Vec<_>>();
                (event, destinations)
            })
        }) else {
            return;
        };
        for relay in destinations {
            self.start_send(id, relay, event.clone(), relays.clone());
        }
    }

    fn start_send(&self, id: PublicationId, relay: RelayUrl, event: Event, relays: Relays) {
        let key = (id, relay.clone());
        if self
            .inner
            .sends
            .lock()
            .expect("Publications send lock poisoned")
            .contains_key(&key)
        {
            return;
        }
        let send = relays.send(relay, event);
        // Wake-only cursor: the map's RelaySend is the sole demand retention.
        let mut changes = send.live().changes();
        let installed = {
            let mut sends = self
                .inner
                .sends
                .lock()
                .expect("Publications send lock poisoned");
            match sends.entry(key.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(PublicationSend::Active(send));
                    true
                }
                Entry::Occupied(_) => false,
            }
        };
        if !installed {
            return;
        }
        let inner = Arc::downgrade(&self.inner);
        let task = self.inner.tasks.track_future(async move {
            loop {
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                let publications = Publications { inner };
                let state = publications
                    .inner
                    .sends
                    .lock()
                    .expect("Publications send lock poisoned")
                    .get(&key)
                    .map(PublicationSend::snapshot);
                let Some(state) = state else {
                    return;
                };
                if matches!(
                    state.phase,
                    RelaySendPhase::Accepted { .. }
                        | RelaySendPhase::Refused { .. }
                        | RelaySendPhase::Ended(_)
                ) {
                    let _ = publications.record_relay_outcome(
                        key.0,
                        key.1.clone(),
                        state.event_id,
                        &state.phase,
                    );
                    let active = publications
                        .inner
                        .sends
                        .lock()
                        .expect("Publications send lock poisoned")
                        .remove(&key);
                    match active {
                        Some(PublicationSend::Active(send)) => {
                            publications
                                .inner
                                .sends
                                .lock()
                                .expect("Publications send lock poisoned")
                                .insert(key, PublicationSend::Final(send.release()));
                        }
                        Some(PublicationSend::Final(result)) => {
                            publications
                                .inner
                                .sends
                                .lock()
                                .expect("Publications send lock poisoned")
                                .insert(key, PublicationSend::Final(result));
                        }
                        None => {}
                    }
                    return;
                }
                drop(publications);
                if changes.changed().await.is_err() {
                    return;
                }
            }
        });
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(task);
        }
    }

    fn install_route(&self, id: PublicationId, description: &RoutedPublicationDescription) {
        if self.route(id).is_some() {
            return;
        }
        let (routing, _in_flight) = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            let Some(routing) = self
                .inner
                .routing
                .lock()
                .expect("Publications lock poisoned")
                .clone()
            else {
                return;
            };
            (routing, self.inner.tasks.token())
        };
        let route = routing.route(RouteRequest::publication(
            description.author(),
            description.kind(),
            description.tags().clone(),
            description.recipients().iter().copied(),
        ));
        let installed = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            let mut routes = self
                .inner
                .routes
                .lock()
                .expect("Publications lock poisoned");
            match routes.entry(id) {
                Entry::Vacant(entry) => {
                    entry.insert(route.clone());
                    true
                }
                Entry::Occupied(_) => false,
            }
        };
        if !installed {
            drop(route);
            return;
        }
        self.consume_route(id, &route);
        self.observe_route(id, route);
    }

    fn observe_route(&self, id: PublicationId, route: Route) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut live = route.live();
        let mut shutdown = self.inner.observer_shutdown.subscribe();
        let inner = Arc::downgrade(&self.inner);
        let task = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            self.inner.tasks.track_future(async move {
                loop {
                    if *shutdown.borrow() {
                        return;
                    }
                    tokio::select! {
                        changed = live.changed() => if changed.is_err() { return; },
                        _ = shutdown.changed() => return,
                    }
                    let Some(inner) = inner.upgrade() else {
                        return;
                    };
                    let publications = Publications { inner };
                    publications.consume_route(id, &route);
                }
            })
        };
        runtime.spawn(task);
    }

    fn consume_route(&self, id: PublicationId, route: &Route) {
        let destinations = route
            .snapshot()
            .destinations()
            .iter()
            .map(|destination| AcquiredDestination::new(destination.relay().clone()))
            .collect();
        let _ = self.acquire_route_destinations(id, &destinations);
    }

    /// Atomically commits a complete Route level before it may create send
    /// demand. This is deliberately owner-local; callers cannot add a routed
    /// relay outside the retained route relationship.
    fn acquire_route_destinations(
        &self,
        id: PublicationId,
        destinations: &BTreeSet<AcquiredDestination>,
    ) -> Result<(), ProgressError> {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        self.ensure_running()?;
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(publication) = next.publications.get_mut(&id) else {
            return Err(ProgressError::UnknownPublication(id));
        };
        if !matches!(publication.write_relays, WriteRelays::Routed) {
            return Err(ProgressError::ExplicitDestinations);
        }
        let mut changed = false;
        for destination in destinations {
            match publication.destinations.get_mut(destination.relay()) {
                Some(_) => {}
                None => {
                    publication
                        .destinations
                        .insert(destination.relay().clone(), destination.clone());
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(());
        }
        ensure_deliveries(publication);
        let (result, changed) = self.commit_progress(next);
        drop(_transition);
        self.notify_changed(changed);
        self.ensure_sends(id);
        result
    }

    fn start_progress_observer(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut events_changed = self.inner.events.subscribe_changes();
        let mut publications_changed = self.subscribe_changes();
        let mut shutdown = self.inner.observer_shutdown.subscribe();
        let inner = Arc::downgrade(&self.inner);
        let task =
            {
                let _transition = self
                    .inner
                    .transition
                    .lock()
                    .expect("Publications lock poisoned");
                if self.ensure_running().is_err() {
                    return;
                }
                self.inner.tasks.track_future(async move {
            loop {
                if *shutdown.borrow() { return; }
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                let publications = Publications { inner };
                publications.advance_signing();
                publications.advance_event_acceptance();
                drop(publications);
                tokio::select! {
                    changed = events_changed.changed() => if changed.is_err() { return; },
                    changed = publications_changed.changed() => if changed.is_err() { return; },
                    _ = shutdown.changed() => return,
                }
            }
            })
            };
        runtime.spawn(task);
    }

    fn sign_one(&self, id: PublicationId) {
        let (builder, author) = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err()
                || self
                    .inner
                    .signing
                    .lock()
                    .expect("Publications signing lock poisoned")
                    .contains_key(&id)
            {
                return;
            }
            let state = self.inner.state.lock().expect("Publications lock poisoned");
            let Some(publication) = state.publications.get(&id) else {
                return;
            };
            if !matches!(
                publication.materialization,
                MaterializationState::WaitingForSigner | MaterializationState::Signing
            ) {
                return;
            }
            let EventInput::Builder(builder) = &publication.input else {
                return;
            };
            (builder.clone(), publication.author)
        };
        let request = self.inner.accounts.wait_and_sign(builder, author);
        self.inner
            .signing
            .lock()
            .expect("Publications signing lock poisoned")
            .insert(id, request.clone());
        // Establish the wake cursor before the first reread. Accounts may
        // complete immediately after returning the retained request.
        let mut changes = request.live().changes();
        let inner = Arc::downgrade(&self.inner);
        let task = self.inner.tasks.track_future(async move {
            loop {
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                let publications = Publications { inner };
                let terminal = publications.consume_signing(id, author, &request);
                drop(publications);
                if terminal || changes.changed().await.is_err() {
                    return;
                }
            }
        });
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(task);
        }
    }

    fn consume_signing(
        &self,
        id: PublicationId,
        author: PublicKey,
        request: &SigningRequest,
    ) -> bool {
        let phase = request.snapshot().phase().clone();
        let (materialization, terminal) = match phase {
            SigningRequestPhase::WaitingForSigner => {
                (MaterializationState::WaitingForSigner, false)
            }
            SigningRequestPhase::Signing => (MaterializationState::Signing, false),
            SigningRequestPhase::Signed(event) => (
                MaterializationState::AwaitingEventAcceptance { event },
                true,
            ),
            SigningRequestPhase::Failed(_) | SigningRequestPhase::Ended(_) => {
                (MaterializationState::SigningRefused, true)
            }
        };
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return true;
        }
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(publication) = next.publications.get_mut(&id) else {
            return true;
        };
        if publication.author != author || !matches!(publication.input, EventInput::Builder(_)) {
            return true;
        }
        if let MaterializationState::AwaitingEventAcceptance { event } = &materialization {
            publication.candidate = Some(event.clone());
        }
        let changed_level = publication.materialization != materialization;
        publication.materialization = materialization;
        let (result, changed) = if changed_level {
            self.commit_progress(next)
        } else {
            (Ok(()), false)
        };
        if terminal || result.is_err() {
            self.inner
                .signing
                .lock()
                .expect("Publications signing lock poisoned")
                .remove(&id);
        }
        drop(_transition);
        self.notify_changed(changed);
        terminal || result.is_err()
    }

    fn accept_one(&self, id: PublicationId) {
        let (event, _in_flight) = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            match self
                .inner
                .state
                .lock()
                .expect("Publications lock poisoned")
                .publications
                .get(&id)
                .map(|publication| &publication.materialization)
            {
                Some(MaterializationState::AwaitingEventAcceptance { event }) => {
                    (event.clone(), self.inner.tasks.token())
                }
                _ => return,
            }
        };
        let acceptance = self.inner.events.accept(event.clone(), None);
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return;
        }
        let materialization = match acceptance {
            Ok(record) if record.event().id == event.id => {
                MaterializationState::Accepted { event_id: event.id }
            }
            Ok(_) => return,
            Err(AcceptanceError::BadId | AcceptanceError::BadSignature) => {
                MaterializationState::EventRefused
            }
            Err(AcceptanceError::ExpiryBlocked) => MaterializationState::EventAcceptanceFailed,
            Err(AcceptanceError::Closed) => return,
            Err(AcceptanceError::Store(_)) => MaterializationState::EventAcceptanceFailed,
            Err(AcceptanceError::Indeterminate(_)) => MaterializationState::EventAcceptanceFailed,
        };
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let Some(publication) = next.publications.get_mut(&id) else {
            return;
        };
        let MaterializationState::AwaitingEventAcceptance { event: current } =
            &publication.materialization
        else {
            return;
        };
        if current != &event {
            return;
        }
        publication.materialization = materialization;
        if matches!(
            publication.materialization,
            MaterializationState::Accepted { .. }
        ) {
            publication.pending_projection = false;
            ensure_deliveries(publication);
        }
        let (_, changed) = self.commit_progress(next);
        drop(_transition);
        self.notify_changed(changed);
        self.ensure_sends(id);
    }

    fn ensure_running(&self) -> Result<(), ProgressError> {
        match self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone()
        {
            PublicationsCondition::Running => Ok(()),
            PublicationsCondition::Failed(error) => Err(ProgressError::Failed(error)),
            PublicationsCondition::Closed => Err(ProgressError::Closed),
        }
    }

    fn commit_progress(
        &self,
        mut next: PublicationStoreState,
    ) -> (Result<(), ProgressError>, bool) {
        next.revision += 1;
        match self.inner.store.commit(next.clone()) {
            StoreCommit::Committed => {
                *self.inner.state.lock().expect("Publications lock poisoned") = next;
                (Ok(()), true)
            }
            StoreCommit::Aborted => {
                let error =
                    StoreFailure::new("publication store aborted a post-acceptance transition");
                let changed = self.fail_locked(error.clone());
                (Err(ProgressError::Failed(error)), changed)
            }
            StoreCommit::Indeterminate(error) => {
                let changed = self.fail_locked(error.clone());
                (Err(ProgressError::Failed(error)), changed)
            }
        }
    }

    #[cfg(test)]
    fn fail(&self, error: StoreFailure) {
        let changed = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            self.fail_locked(error)
        };
        self.notify_changed(changed);
    }

    fn fail_locked(&self, error: StoreFailure) -> bool {
        let mut condition = self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned");
        if matches!(*condition, PublicationsCondition::Running) {
            *condition = PublicationsCondition::Failed(error);
            let mut sends = self
                .inner
                .sends
                .lock()
                .expect("Publications send lock poisoned");
            let current = std::mem::take(&mut *sends);
            for (key, send) in current {
                match send {
                    PublicationSend::Active(send)
                        if matches!(
                            send.snapshot().phase,
                            RelaySendPhase::Accepted { .. }
                                | RelaySendPhase::Refused { .. }
                                | RelaySendPhase::Ended(_)
                        ) =>
                    {
                        sends.insert(key, PublicationSend::Final(send.release()));
                    }
                    PublicationSend::Final(result) => {
                        sends.insert(key, PublicationSend::Final(result));
                    }
                    PublicationSend::Active(_) => {}
                }
            }
            true
        } else {
            false
        }
    }

    fn notify_changed(&self, changed: bool) {
        if changed {
            let revision = self
                .inner
                .state
                .lock()
                .expect("Publications lock poisoned")
                .revision;
            self.inner.signal.send_modify(|published| {
                *published = (*published).max(revision);
            });
        }
    }

    fn relay_send_state(&self, id: PublicationId, relay: &RelayUrl) -> Option<Arc<RelaySendState>> {
        self.inner
            .sends
            .lock()
            .expect("Publications send lock poisoned")
            .get(&(id, relay.clone()))
            .map(PublicationSend::snapshot)
    }
}

/// A retained identity; dropping it never changes durable publication state.
#[derive(Clone)]
pub struct Publication<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    publications: Publications<P, S, C>,
    id: PublicationId,
    receiver: Arc<tokio::sync::Mutex<watch::Receiver<u64>>>,
}

impl<P: PublicationStore, S: EventStore, C: Clock> Publication<P, S, C> {
    /// Returns this retained publication's durable identity.
    pub fn id(&self) -> PublicationId {
        self.id
    }
    /// Returns the current publication state, if it has not been removed.
    pub fn current(&self) -> Option<PublicationState> {
        self.publications.current().publication(self.id).cloned()
    }
    /// Returns the current condition of the Publications owner.
    pub fn condition(&self) -> PublicationsCondition {
        self.publications.current().condition().clone()
    }

    /// The exact retained implicit route, when routing has been installed.
    /// Explicit publications always return `None`.
    pub fn route(&self) -> Option<Route> {
        self.current()
            .filter(|state| matches!(state.write_relays(), WriteRelays::Routed))
            .and_then(|_| self.publications.route(self.id))
    }

    /// Returns the relay operation's current factual state without retaining
    /// connection demand. The durable delivery policy remains in `current()`.
    pub fn relay_send_state(&self, relay: &RelayUrl) -> Option<Arc<RelaySendState>> {
        self.publications.relay_send_state(self.id, relay)
    }

    /// Subscribes to owner changes that may affect this publication's state.
    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.publications.subscribe_changes()
    }

    /// Wake-only edge for this owner.  Reread `current()` and `condition()`
    /// after every wake; a failed owner is not a terminal publication result.
    pub async fn changed(&self) -> bool {
        self.receiver.lock().await.changed().await.is_ok()
    }
}

/// Explains why a new publication could not be durably accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// The app selected explicit delivery but supplied no destinations.
    EmptyDestinations,
    Closed {
        id: PublicationId,
    },
    NoCurrentAccount {
        id: PublicationId,
    },
    /// The selected unsigned author has no attached signing capability.
    NoSigner {
        id: PublicationId,
        account: PublicKey,
    },
    Aborted {
        id: PublicationId,
    },
    Indeterminate {
        id: PublicationId,
        error: StoreFailure,
    },
    Failed {
        id: PublicationId,
        error: StoreFailure,
    },
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyDestinations => {
                f.write_str("an explicit publication requires at least one relay")
            }
            Self::Closed { id } => write!(f, "publication {id} owner is closed"),
            Self::NoCurrentAccount { id } => {
                write!(f, "publication {id} has no current account")
            }
            Self::NoSigner { id, account } => {
                write!(f, "publication {id} has no signer attached for {account}")
            }
            Self::Aborted { id } => write!(f, "publication {id} was not accepted"),
            Self::Indeterminate { id, error } => {
                write!(f, "publication {id} acceptance is indeterminate: {error}")
            }
            Self::Failed { id, error } => {
                write!(f, "publication {id} acceptance failed: {error}")
            }
        }
    }
}

impl std::error::Error for PublishError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Indeterminate { error, .. } | Self::Failed { error, .. } => Some(error),
            Self::EmptyDestinations
            | Self::Closed { .. }
            | Self::NoCurrentAccount { .. }
            | Self::NoSigner { .. }
            | Self::Aborted { .. } => None,
        }
    }
}

/// Explains why a delivery-progress transition could not be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressError {
    Closed,
    Failed(StoreFailure),
    UnknownPublication(PublicationId),
    WrongDelivery,
    ExplicitDestinations,
}

fn ensure_deliveries(publication: &mut PublicationState) {
    let MaterializationState::Accepted { event_id } = publication.materialization else {
        return;
    };
    for relay in publication.destinations.keys() {
        publication
            .deliveries
            .entry(relay.clone())
            .or_insert_with(|| Delivery {
                relay: relay.clone(),
                event_id,
                state: DeliveryState::Waiting,
            });
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireState {
    revision: u64,
    publications: Vec<WirePublication>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WirePublication {
    id: String,
    author: String,
    input: WireInput,
    write_relays: WireRelays,
    pending_projection: bool,
    candidate: Option<String>,
    materialization: WireMaterialization,
    destinations: Vec<WireDestination>,
    deliveries: Vec<WireDelivery>,
}
#[derive(Serialize, Deserialize)]
enum WireInput {
    Builder {
        kind: u16,
        tags: String,
        content: String,
        created_at: Option<u64>,
    },
    Signed(String),
}
#[derive(Serialize, Deserialize)]
enum WireRelays {
    Routed,
    To(Vec<String>),
}
#[derive(Serialize, Deserialize)]
enum WireMaterialization {
    WaitingForSigner,
    Signing,
    AwaitingEventAcceptance(String),
    Accepted(String),
    SigningRefused,
    EventRefused,
    EventAcceptanceFailed,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireDelivery {
    relay: String,
    event_id: String,
    state: u8,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireDestination {
    relay: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reasons: Vec<u8>,
}

/// Backend support: serializes a complete owner level, including exact input.
pub fn encode_store_state(state: &PublicationStoreState) -> Result<Vec<u8>, StoreFailure> {
    let publications = state
        .publications
        .values()
        .map(|publication| {
            let input = match &publication.input {
                EventInput::Builder(builder) => WireInput::Builder {
                    kind: builder.kind.as_u16(),
                    tags: serde_json::to_string(&builder.tags).map_err(codec)?,
                    content: builder.content.clone(),
                    created_at: builder.created_at.map(|time| time.as_secs()),
                },
                EventInput::Signed(event) => {
                    WireInput::Signed(serde_json::to_string(event).map_err(codec)?)
                }
            };
            let write_relays = match &publication.write_relays {
                WriteRelays::Routed => WireRelays::Routed,
                WriteRelays::To(relays) => {
                    WireRelays::To(relays.iter().map(ToString::to_string).collect())
                }
            };
            let materialization = match &publication.materialization {
                MaterializationState::WaitingForSigner => WireMaterialization::WaitingForSigner,
                MaterializationState::Signing => WireMaterialization::Signing,
                MaterializationState::AwaitingEventAcceptance { event } => {
                    WireMaterialization::AwaitingEventAcceptance(
                        serde_json::to_string(event).map_err(codec)?,
                    )
                }
                MaterializationState::Accepted { event_id } => {
                    WireMaterialization::Accepted(event_id.to_string())
                }
                MaterializationState::SigningRefused => WireMaterialization::SigningRefused,
                MaterializationState::EventRefused => WireMaterialization::EventRefused,
                MaterializationState::EventAcceptanceFailed => {
                    WireMaterialization::EventAcceptanceFailed
                }
            };
            Ok(WirePublication {
                id: publication.id.to_string(),
                author: publication.author.to_string(),
                input,
                write_relays,
                pending_projection: publication.pending_projection,
                candidate: publication
                    .candidate
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(codec)?,
                materialization,
                destinations: publication
                    .destinations
                    .values()
                    .map(|destination| WireDestination {
                        relay: destination.relay.to_string(),
                        // Retain the field in the wire shape so old records remain
                        // readable without making router policy publication state.
                        reasons: Vec::new(),
                    })
                    .collect(),
                deliveries: publication
                    .deliveries
                    .values()
                    .map(|delivery| WireDelivery {
                        relay: delivery.relay.to_string(),
                        event_id: delivery.event_id.to_string(),
                        state: match delivery.state {
                            DeliveryState::Waiting => 0,
                            DeliveryState::Accepted => 1,
                            DeliveryState::Refused => 2,
                            DeliveryState::Stopped => 3,
                        },
                    })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, StoreFailure>>()?;
    serde_json::to_vec(&WireState {
        revision: state.revision,
        publications,
    })
    .map_err(codec)
}

/// Backend support: reconstructs only complete durable owner levels.
pub fn decode_store_state(bytes: &[u8]) -> Result<PublicationStoreState, StoreFailure> {
    let wire: WireState = serde_json::from_slice(bytes).map_err(codec)?;
    let mut publications = BTreeMap::new();
    for publication in wire.publications {
        let id = PublicationId::parse(&publication.id)?;
        let author = PublicKey::parse(&publication.author)
            .map_err(|_| StoreFailure::new("invalid persisted publication author"))?;
        let input = match publication.input {
            WireInput::Builder {
                kind,
                tags,
                content,
                created_at,
            } => EventInput::Builder(EventBuilder {
                kind: Kind::from(kind),
                tags: serde_json::from_str::<Tags>(&tags).map_err(codec)?,
                content,
                created_at: created_at.map(Timestamp::from_secs),
            }),
            WireInput::Signed(event) => {
                EventInput::Signed(serde_json::from_str(&event).map_err(codec)?)
            }
        };
        let write_relays = match publication.write_relays {
            WireRelays::Routed => WriteRelays::Routed,
            WireRelays::To(relays) => WriteRelays::To(
                relays
                    .into_iter()
                    .map(|relay| {
                        RelayUrl::parse(&relay)
                            .map_err(|_| StoreFailure::new("invalid persisted relay"))
                    })
                    .collect::<Result<_, _>>()?,
            ),
        };
        let materialization = match publication.materialization {
            WireMaterialization::WaitingForSigner => MaterializationState::WaitingForSigner,
            WireMaterialization::Signing => MaterializationState::Signing,
            WireMaterialization::AwaitingEventAcceptance(event) => {
                MaterializationState::AwaitingEventAcceptance {
                    event: serde_json::from_str(&event).map_err(codec)?,
                }
            }
            WireMaterialization::Accepted(id) => MaterializationState::Accepted {
                event_id: EventId::parse(&id)
                    .map_err(|_| StoreFailure::new("invalid persisted event id"))?,
            },
            WireMaterialization::SigningRefused => MaterializationState::SigningRefused,
            WireMaterialization::EventRefused => MaterializationState::EventRefused,
            WireMaterialization::EventAcceptanceFailed => {
                MaterializationState::EventAcceptanceFailed
            }
        };
        let destinations = publication
            .destinations
            .into_iter()
            .map(|destination| {
                let relay = RelayUrl::parse(&destination.relay)
                    .map_err(|_| StoreFailure::new("invalid persisted destination relay"))?;
                // Destination reasons were router-policy metadata. Accept and
                // discard every legacy value during decode.
                let _legacy_reasons = destination.reasons;
                Ok((relay.clone(), AcquiredDestination { relay }))
            })
            .collect::<Result<BTreeMap<_, _>, StoreFailure>>()?;
        let deliveries = publication
            .deliveries
            .into_iter()
            .map(|delivery| {
                Ok((
                    RelayUrl::parse(&delivery.relay)
                        .map_err(|_| StoreFailure::new("invalid persisted delivery relay"))?,
                    Delivery {
                        relay: RelayUrl::parse(&delivery.relay)
                            .map_err(|_| StoreFailure::new("invalid persisted delivery relay"))?,
                        event_id: EventId::parse(&delivery.event_id).map_err(|_| {
                            StoreFailure::new("invalid persisted delivery event id")
                        })?,
                        state: match delivery.state {
                            0 => DeliveryState::Waiting,
                            1 => DeliveryState::Accepted,
                            2 => DeliveryState::Refused,
                            3 => DeliveryState::Stopped,
                            _ => return Err(StoreFailure::new("invalid persisted delivery state")),
                        },
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, StoreFailure>>()?;
        let candidate = publication
            .candidate
            .map(|event| serde_json::from_str(&event).map_err(codec))
            .transpose()?;
        publications.insert(
            id,
            PublicationState {
                id,
                author,
                input,
                write_relays,
                pending_projection: publication.pending_projection,
                candidate,
                materialization,
                destinations,
                deliveries,
            },
        );
    }
    Ok(PublicationStoreState {
        revision: wire.revision,
        publications,
    })
}

fn codec(error: serde_json::Error) -> StoreFailure {
    StoreFailure::new(format!("publication codec failure: {error}"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, mpsc};

    use fava_accounts::{Signer, SignerAvailability, SignerError};
    use fava_event_store_memory::MemoryEventStore;
    use fava_events::{
        EventCoordinate, EventStoreDecision, EventStoreTransactionError, Events, RelayUrl,
    };
    use fava_live::Value;
    use fava_routing::{InitialCheck, RoutePortion, Router, RouterOutput, Routers};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{
        EventBuilder, FinalizeEvent, Keys, Kind, SignEvent, Timestamp, UnsignedEvent,
    };

    use super::*;

    fn relay(value: &str) -> RelayUrl {
        RelayUrl::parse(value).unwrap()
    }
    fn signed(keys: &Keys, content: &str) -> Event {
        EventBuilder::new(Kind::TextNote, content)
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(keys)
            .unwrap()
    }
    fn owner(
        store: MemoryPublicationStore,
    ) -> Publications<MemoryPublicationStore, MemoryEventStore> {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        Publications::new(store, Accounts::new(), events).unwrap()
    }

    fn assert_admitted(snapshot: &PublicationsSnapshot, id: PublicationId, event: &Event) {
        let publication = snapshot
            .publication(id)
            .expect("admitted publication missing");
        assert_eq!(publication.id(), id);
        assert!(matches!(publication.input(), EventInput::Signed(actual) if actual == event));
        assert_eq!(publication.materialization().event_id(), Some(event.id));
    }

    fn assert_accepted_delivery(
        snapshot: &PublicationsSnapshot,
        id: PublicationId,
        relay: &RelayUrl,
        event: &Event,
    ) {
        let delivery = snapshot
            .publication(id)
            .expect("delivered publication missing")
            .deliveries()
            .find(|delivery| delivery.relay() == relay)
            .expect("exact delivery missing");
        assert_eq!(delivery.event_id(), event.id);
        assert_eq!(delivery.state(), DeliveryState::Accepted);
    }

    #[derive(Clone)]
    struct DelayedAcceptanceStore {
        inner: MemoryEventStore,
        delay_next: Arc<AtomicBool>,
        entered: mpsc::Sender<()>,
        release: Arc<Mutex<mpsc::Receiver<()>>>,
    }

    impl EventStore for DelayedAcceptanceStore {
        type Error = std::convert::Infallible;

        fn read(&self) -> Result<fava_events::EventsSnapshot, Self::Error> {
            self.inner.read()
        }

        fn transact<T>(
            &self,
            decide: impl FnOnce(&fava_events::EventsSnapshot) -> EventStoreDecision<T>,
        ) -> Result<T, EventStoreTransactionError<Self::Error>> {
            if self.delay_next.swap(false, Ordering::SeqCst) {
                self.entered.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            }
            self.inner.transact(decide)
        }
    }

    fn accepted_reference(event: Event, relay: Option<RelayUrl>) -> AcceptedEventReference {
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let record = events.accept(event, relay).unwrap();
        AcceptedEventReference::from_record(&record)
    }

    fn rows(builder: &EventBuilder) -> Vec<Vec<String>> {
        builder
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect()
    }

    #[test]
    fn tag_value_preserves_raw_rows_and_adds_complete_typed_references() {
        let author = Keys::generate();
        let mentioned = Keys::generate();
        let relay = relay("wss://target.example");
        let target = accepted_reference(
            EventBuilder::new(Kind::Custom(30023), "addressable")
                .tag(Tag::parse(["d", "article"]).unwrap())
                .custom_created_at(Timestamp::from_secs(1))
                .finalize(&author)
                .unwrap(),
            Some(relay.clone()),
        );
        let unknown = Tag::parse(["unknown", "raw", "unchanged"]).unwrap();
        let builder = EventBuilder::new(Kind::TextNote, "mixed")
            .tag_value(unknown.clone())
            .unwrap()
            .tag_value(mentioned.public_key())
            .unwrap()
            .tag_value(EventReference::new(target.clone()))
            .unwrap();
        assert_eq!(rows(&builder)[0], unknown.as_slice());
        assert_eq!(
            rows(&builder)[1],
            vec!["p".to_owned(), mentioned.public_key().to_hex()]
        );
        assert_eq!(
            rows(&builder)[2],
            vec![
                "e".to_owned(),
                target.event().id.to_string(),
                relay.to_string()
            ]
        );
        assert_eq!(
            rows(&builder)[3],
            vec!["p".to_owned(), author.public_key().to_hex()]
        );
        assert_eq!(
            rows(&builder)[4],
            [
                "a".to_owned(),
                format!("30023:{}:article", author.public_key().to_hex()),
                relay.to_string(),
            ]
        );
    }

    #[test]
    fn typed_reference_uses_only_explicit_or_single_occurrence_hints() {
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "hint")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let target = accepted_reference(event, None);
        assert_eq!(repost(&target), Err(ConstructionError::MissingRelayHint));

        let relay = relay("wss://explicit-hint.example");
        let repost = repost(&target.clone().with_relay_hint(relay.clone())).unwrap();
        assert_eq!(
            rows(&repost)[0],
            vec![
                "e".to_owned(),
                target.event().id.to_string(),
                relay.to_string()
            ]
        );
    }

    #[test]
    fn reply_builds_marked_nip10_root_and_parent_rows() {
        let root_keys = Keys::generate();
        let parent_keys = Keys::generate();
        let relay = relay("wss://thread.example");
        let root = EventBuilder::new(Kind::TextNote, "root")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&root_keys)
            .unwrap();
        let parent = EventBuilder::new(Kind::TextNote, "parent")
            .tag(
                Tag::parse([
                    "e",
                    root.id.to_string().as_str(),
                    relay.to_string().as_str(),
                    "root",
                    root.pubkey.to_hex().as_str(),
                ])
                .unwrap(),
            )
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&parent_keys)
            .unwrap();
        let target = accepted_reference(parent.clone(), Some(relay.clone()));
        let builder = reply(&target).unwrap();
        assert_eq!(builder.kind, Kind::TextNote);
        assert_eq!(
            rows(&builder),
            vec![
                vec![
                    "e".to_owned(),
                    root.id.to_string(),
                    relay.to_string(),
                    "root".to_owned(),
                    root.pubkey.to_hex(),
                ],
                vec![
                    "e".to_owned(),
                    parent.id.to_string(),
                    relay.to_string(),
                    "reply".to_owned(),
                    parent.pubkey.to_hex(),
                ],
                vec!["p".to_owned(), parent.pubkey.to_hex()],
            ]
        );
    }

    #[test]
    fn reply_to_comment_carries_root_scope_and_names_the_exact_parent() {
        let root_keys = Keys::generate();
        let comment_keys = Keys::generate();
        let relay = relay("wss://comment.example");
        let root = EventBuilder::new(Kind::Custom(1063), "file")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&root_keys)
            .unwrap();
        let comment = EventBuilder::new(Kind::Custom(1111), "comment")
            .tag(
                Tag::parse([
                    "E",
                    root.id.to_string().as_str(),
                    relay.to_string().as_str(),
                    root.pubkey.to_hex().as_str(),
                ])
                .unwrap(),
            )
            .tag(Tag::parse(["K", "1063"]).unwrap())
            .tag(
                Tag::parse([
                    "P",
                    root.pubkey.to_hex().as_str(),
                    relay.to_string().as_str(),
                ])
                .unwrap(),
            )
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&comment_keys)
            .unwrap();
        let builder = reply(&accepted_reference(comment.clone(), Some(relay.clone()))).unwrap();
        assert_eq!(builder.kind, Kind::Custom(1111));
        assert_eq!(
            rows(&builder),
            vec![
                vec![
                    "E".to_owned(),
                    root.id.to_string(),
                    relay.to_string(),
                    root.pubkey.to_hex(),
                ],
                vec!["K".to_owned(), "1063".to_owned()],
                vec!["P".to_owned(), root.pubkey.to_hex(), relay.to_string()],
                vec![
                    "e".to_owned(),
                    comment.id.to_string(),
                    relay.to_string(),
                    comment.pubkey.to_hex(),
                ],
                vec!["k".to_owned(), "1111".to_owned()],
                vec!["p".to_owned(), comment.pubkey.to_hex(), relay.to_string()],
            ]
        );
    }

    #[test]
    fn reply_to_addressable_target_names_root_scope_and_exact_version_parent() {
        let keys = Keys::generate();
        let relay = relay("wss://addressable-comment.example");
        let target = EventBuilder::new(Kind::Custom(30023), "article")
            .tag(Tag::parse(["d", "chapter"]).unwrap())
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let builder = reply(&accepted_reference(target.clone(), Some(relay.clone()))).unwrap();
        assert_eq!(builder.kind, Kind::Custom(1111));
        assert_eq!(
            rows(&builder),
            vec![
                vec![
                    "A".to_owned(),
                    format!("30023:{}:chapter", target.pubkey.to_hex()),
                    relay.to_string(),
                ],
                vec!["K".to_owned(), "30023".to_owned()],
                vec!["P".to_owned(), target.pubkey.to_hex(), relay.to_string()],
                vec![
                    "a".to_owned(),
                    format!("30023:{}:chapter", target.pubkey.to_hex()),
                    relay.to_string(),
                ],
                vec![
                    "e".to_owned(),
                    target.id.to_string(),
                    relay.to_string(),
                    target.pubkey.to_hex(),
                ],
                vec!["k".to_owned(), "30023".to_owned()],
                vec!["p".to_owned(), target.pubkey.to_hex(), relay.to_string()],
            ]
        );
    }

    #[test]
    fn tagged_builder_remains_the_exact_durable_publication_input() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let author = Keys::generate();
        let mentioned = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner {
                keys: author.clone(),
            }))
            .unwrap();
        accounts.select_account(author.public_key()).unwrap();
        let publications = Publications::new(
            store.clone(),
            accounts.clone(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let builder = EventBuilder::new(Kind::TextNote, "durable tagged builder")
            .tag_value(Tag::parse(["unknown", "raw"]).unwrap())
            .unwrap()
            .tag_value(mentioned.public_key())
            .unwrap();
        let publication = publications
            .publish(PublicationInput::builder(
                builder.clone(),
                WriteRelays::to([]),
            ))
            .unwrap();
        drop(publication);
        drop(publications);

        let reopened = Publications::new(
            store,
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let snapshot = reopened.current();
        let persisted = snapshot.publications().next().unwrap();
        assert_eq!(persisted.input().tags(), &builder.tags);
    }

    #[test]
    fn repost_uses_pinned_kind_body_references_and_protected_content() {
        let keys = Keys::generate();
        let relay = relay("wss://repost.example");
        let note = EventBuilder::new(Kind::TextNote, "note")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let note_target = accepted_reference(note.clone(), Some(relay.clone()));
        let note_repost = repost(&note_target).unwrap();
        assert_eq!(note_repost.kind, Kind::Custom(6));
        assert_eq!(note_repost.content, serde_json::to_string(&note).unwrap());
        assert_eq!(
            rows(&note_repost),
            vec![
                vec!["e".to_owned(), note.id.to_string(), relay.to_string()],
                vec!["p".to_owned(), note.pubkey.to_hex()],
            ]
        );

        let address = EventBuilder::new(Kind::Custom(30023), "article")
            .tag(Tag::parse(["d", "post"]).unwrap())
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap();
        let generic = repost(&accepted_reference(address.clone(), Some(relay.clone()))).unwrap();
        assert_eq!(generic.kind, Kind::Custom(16));
        assert_eq!(rows(&generic)[2], ["k", "30023"]);
        assert_eq!(
            rows(&generic)[3],
            [
                "a".to_owned(),
                format!("30023:{}:post", address.pubkey.to_hex()),
                relay.to_string(),
            ]
        );

        let protected = EventBuilder::new(Kind::TextNote, "hidden")
            .tag(Tag::parse(["-"]).unwrap())
            .custom_created_at(Timestamp::from_secs(3))
            .finalize(&keys)
            .unwrap();
        assert!(
            repost(&accepted_reference(protected, Some(relay)))
                .unwrap()
                .content
                .is_empty()
        );
    }

    #[derive(Clone)]
    struct TestRoute {
        value: Value<RouterOutput>,
    }

    impl TestRoute {
        fn new(destinations: impl IntoIterator<Item = AcquiredDestination>) -> Self {
            Self {
                value: Value::new(RouterOutput::new(
                    destinations
                        .into_iter()
                        .map(|destination| destination.relay),
                    InitialCheck::Succeeded,
                )),
            }
        }

        fn set(&self, destinations: impl IntoIterator<Item = AcquiredDestination>) {
            let _ = self.value.set(RouterOutput::new(
                destinations
                    .into_iter()
                    .map(|destination| destination.relay),
                InitialCheck::Succeeded,
            ));
        }

        fn routing(&self) -> Routing {
            let routing = Routing::new();
            routing
                .install(Routers::new().with(TestRouter(self.clone())))
                .unwrap();
            routing
        }
    }

    struct TestRouter(TestRoute);

    impl Router for TestRouter {
        fn request(&self, _: &RoutePortion) -> fava_live::Live<RouterOutput> {
            self.0.value.live()
        }
    }

    #[test]
    fn routed_description_is_fixed_from_unsigned_accepted_input_before_signing() {
        let accounts = Accounts::new();
        let author = Keys::generate();
        let recipient = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner {
                keys: author.clone(),
            }))
            .unwrap();
        accounts.select_account(author.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, events).unwrap();
        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "offline routed").tag(
                    nostr::prelude::Tag::parse(["p", recipient.public_key().to_hex().as_str()])
                        .unwrap(),
                ),
                WriteRelays::Routed,
            ))
            .unwrap();
        let state = publication.current().unwrap();
        assert!(matches!(
            state.materialization(),
            MaterializationState::WaitingForSigner
        ));
        let description = state
            .routed_description()
            .expect("routed unsigned publication retains its route facts");
        assert_eq!(description.author(), author.public_key());
        assert_eq!(description.kind(), Kind::TextNote);
        assert_eq!(
            description.recipients(),
            &BTreeSet::from([recipient.public_key()])
        );
        assert_eq!(description.tags(), state.input().tags());

        let explicit = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "explicit"),
                WriteRelays::to([]),
            ))
            .unwrap();
        assert!(explicit.current().unwrap().routed_description().is_none());
    }

    struct CountingSigner {
        keys: Keys,
        calls: Arc<AtomicUsize>,
    }

    impl Signer for CountingSigner {
        fn public_key(&self) -> PublicKey {
            self.keys.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Err(SignerError::new("signed input must not ask Accounts"))
        }
    }

    struct UnavailableSigner {
        keys: Keys,
    }

    impl Signer for UnavailableSigner {
        fn public_key(&self) -> PublicKey {
            self.keys.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Unavailable
        }

        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            Err(SignerError::new("unavailable signer must not be invoked"))
        }
    }

    struct DelayedSigner {
        keys: Keys,
        started: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }

    impl Signer for DelayedSigner {
        fn public_key(&self) -> PublicKey {
            self.keys.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, event: UnsignedEvent) -> Result<Event, SignerError> {
            self.started.store(true, Ordering::SeqCst);
            let (released, wake) = &*self.release;
            let mut released = released.lock().expect("delayed signer lock poisoned");
            while !*released {
                released = wake.wait(released).expect("delayed signer lock poisoned");
            }
            let result = self
                .keys
                .sign_event(event)
                .map_err(|error| SignerError::new(error.to_string()));
            self.finished.store(true, Ordering::SeqCst);
            result
        }
    }

    async fn wait_for_materialization(
        publication: &Publication<MemoryPublicationStore, MemoryEventStore>,
        matches: impl Fn(&MaterializationState) -> bool,
    ) {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if publication
                    .current()
                    .is_some_and(|state| matches(state.materialization()))
                {
                    return;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("publication did not make expected progress");
    }

    #[test]
    fn signed_event_never_needs_an_account_and_keeps_exact_identity() {
        let store = MemoryPublicationStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let accounts = Accounts::new();
        let account = Keys::generate();
        accounts
            .add_signer(Arc::new(CountingSigner {
                keys: account.clone(),
                calls: Arc::clone(&calls),
            }))
            .unwrap();
        accounts.select_account(account.public_key()).unwrap();
        let publications = Publications::new(
            store,
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let keys = Keys::generate();
        let event = signed(&keys, "externally signed");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay("wss://one.example")]),
            ))
            .unwrap();

        publications.advance_signing();
        assert!(matches!(
            publication.current().unwrap().materialization(),
            MaterializationState::AwaitingEventAcceptance { .. }
        ));
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        assert_eq!(state.author(), keys.public_key());
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(!state.pending_projection());
        assert_eq!(
            publications.current().test_pending_sends()[0].event(),
            &event
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "Accounts was never invoked"
        );
    }

    #[test]
    fn aborted_acceptance_has_an_attempted_id_but_no_visible_fact() {
        let store = MemoryPublicationStore::new();
        store.push_outcome(StoreCommit::Aborted);
        let publications = owner(store);
        let error = match publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "no"),
            WriteRelays::to([]),
        )) {
            Err(error) => error,
            Ok(_) => panic!("acceptance unexpectedly committed"),
        };
        let PublishError::Aborted { id } = error else {
            panic!("expected aborted")
        };
        assert!(publications.current().publication(id).is_none());
        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Running
        ));
    }

    #[test]
    fn indeterminate_acceptance_fails_the_owner_without_exposing_the_attempt() {
        let store = MemoryPublicationStore::new();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "uncertain fsync",
        )));
        let publications = owner(store);
        let error = match publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "no"),
            WriteRelays::to([]),
        )) {
            Err(error) => error,
            Ok(_) => panic!("acceptance unexpectedly committed"),
        };
        let PublishError::Indeterminate { id, .. } = error else {
            panic!("expected indeterminate")
        };
        assert!(publications.current().publication(id).is_none());
        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Failed(_)
        ));
    }

    #[test]
    fn admission_commit_pause_serializes_two_admissions_before_installing_current_state() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let first_event = signed(&Keys::generate(), "first paused admission");
        let second_event = signed(&Keys::generate(), "second competing admission");
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        publications.pause_after_next_successful_admission_commit(AdmissionCommitPause {
            entered,
            release: Mutex::new(released),
        });

        let first = publications.clone();
        let first_event_for_call = first_event.clone();
        let (first_result, first_returned) = mpsc::channel();
        let first_call = std::thread::spawn(move || {
            first_result
                .send(
                    first
                        .publish(PublicationInput::signed(
                            first_event_for_call,
                            WriteRelays::to([]),
                        ))
                        .map(|publication| publication.id()),
                )
                .unwrap();
        });
        let serialization_held = observed_entry.recv().unwrap();

        let second = publications.clone();
        let second_event_for_call = second_event.clone();
        let (second_result, second_returned) = mpsc::channel();
        let second_call = std::thread::spawn(move || {
            second_result
                .send(
                    second
                        .publish(PublicationInput::signed(
                            second_event_for_call,
                            WriteRelays::to([]),
                        ))
                        .map(|publication| publication.id()),
                )
                .unwrap();
        });
        let second_before_release =
            (!serialization_held).then(|| second_returned.recv().unwrap().unwrap());

        release.send(()).unwrap();
        let first_id = first_returned.recv().unwrap().unwrap();
        let second_id =
            second_before_release.unwrap_or_else(|| second_returned.recv().unwrap().unwrap());
        first_call.join().unwrap();
        second_call.join().unwrap();

        assert_ne!(first_id, second_id);
        assert!(
            serialization_held,
            "a competing admission completed while the committed first admission was paused"
        );
        let current = publications.current();
        assert_admitted(&current, first_id, &first_event);
        assert_admitted(&current, second_id, &second_event);
        let reopened = owner(store);
        let durable = reopened.current();
        assert_admitted(&durable, first_id, &first_event);
        assert_admitted(&durable, second_id, &second_event);
    }

    #[test]
    fn admission_commit_pause_serializes_admission_with_delivery_progress() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let delivered_event = signed(&Keys::generate(), "delivery alongside admission");
        let relay = relay("wss://delivery.example");
        let delivered = publications
            .publish(PublicationInput::signed(
                delivered_event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        let admission_event = signed(&Keys::generate(), "paused admission alongside delivery");
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        publications.pause_after_next_successful_admission_commit(AdmissionCommitPause {
            entered,
            release: Mutex::new(released),
        });

        let admitting = publications.clone();
        let admission_event_for_call = admission_event.clone();
        let (admission_result, admission_returned) = mpsc::channel();
        let admission_call = std::thread::spawn(move || {
            admission_result
                .send(
                    admitting
                        .publish(PublicationInput::signed(
                            admission_event_for_call,
                            WriteRelays::to([]),
                        ))
                        .map(|publication| publication.id()),
                )
                .unwrap();
        });
        let serialization_held = observed_entry.recv().unwrap();

        let progressing = publications.clone();
        let delivery_id = delivered.id();
        let delivery_relay = relay.clone();
        let delivered_event_for_call = delivered_event.clone();
        let (delivery_result, delivery_returned) = mpsc::channel();
        let delivery_call = std::thread::spawn(move || {
            delivery_result
                .send(progressing.inject_delivery_for_test(
                    delivery_id,
                    delivery_relay,
                    delivered_event_for_call.id,
                    DeliveryState::Accepted,
                ))
                .unwrap();
        });
        let delivery_before_release =
            (!serialization_held).then(|| delivery_returned.recv().unwrap().unwrap());

        release.send(()).unwrap();
        let admission_id = admission_returned.recv().unwrap().unwrap();
        delivery_before_release.unwrap_or_else(|| delivery_returned.recv().unwrap().unwrap());
        admission_call.join().unwrap();
        delivery_call.join().unwrap();

        assert_ne!(admission_id, delivered.id());
        assert!(
            serialization_held,
            "delivery completed while the committed admission was paused"
        );
        let current = publications.current();
        assert_admitted(&current, admission_id, &admission_event);
        assert_accepted_delivery(&current, delivered.id(), &relay, &delivered_event);
        let reopened = owner(store);
        let durable = reopened.current();
        assert_admitted(&durable, admission_id, &admission_event);
        assert_accepted_delivery(&durable, delivered.id(), &relay, &delivered_event);
    }

    #[test]
    fn post_acceptance_failure_freezes_pending_overlap_and_withdraws_demand() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let event = signed(&Keys::generate(), "overlap");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay("wss://one.example")]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Aborted);

        publications.advance_event_acceptance();

        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Failed(_)
        ));
        let state = publication.current().unwrap();
        assert!(state.pending_projection());
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(publications.current().test_pending_sends().is_empty());
        assert!(!state.is_terminal());
    }

    #[test]
    fn indeterminate_after_events_acceptance_freezes_the_same_overlap() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let event = signed(&Keys::generate(), "overlap");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay("wss://one.example")]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new("lost ack")));

        publications.advance_event_acceptance();

        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
        let state = publication.current().unwrap();
        assert!(state.pending_projection());
        assert_eq!(state.materialization().event_id(), Some(event.id));
        assert!(publications.current().test_pending_sends().is_empty());
        assert!(!state.is_terminal());
    }

    #[test]
    fn obsolete_events_result_does_not_advance_a_failed_publication_owner() {
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let event_store = DelayedAcceptanceStore {
            inner: MemoryEventStore::new(),
            delay_next: Arc::new(AtomicBool::new(true)),
            entered,
            release: Arc::new(Mutex::new(released)),
        };
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            Events::new(event_store).unwrap(),
        )
        .unwrap();
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "stale Events result"),
                WriteRelays::to([]),
            ))
            .unwrap();
        let advancing = publications.clone();
        let (returned, observed_return) = mpsc::channel();
        let advance = std::thread::spawn(move || {
            advancing.advance_event_acceptance();
            returned.send(()).unwrap();
        });
        observed_entry
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("Events acceptance did not reach the delayed store");

        publications.fail(StoreFailure::new("newer owner failure"));
        release.send(()).unwrap();

        observed_return
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("Events acceptance did not return");
        advance.join().unwrap();
        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
        assert!(matches!(
            publication.current().unwrap().materialization(),
            MaterializationState::AwaitingEventAcceptance { .. }
        ));
    }

    #[test]
    fn failed_owner_rejects_new_acceptance() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "first"),
                WriteRelays::to([]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Aborted);
        publications.advance_event_acceptance();

        assert!(matches!(
            publications.publish(PublicationInput::signed(
                signed(&Keys::generate(), "second"),
                WriteRelays::to([]),
            )),
            Err(PublishError::Failed { .. })
        ));
        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
    }

    #[tokio::test]
    async fn failed_owner_wakes_a_publication_handle_once_with_failure_visible() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "wake"),
                WriteRelays::to([]),
            ))
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new("lost ack")));

        publications.advance_event_acceptance();
        assert!(publication.changed().await);
        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(_)
        ));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), publication.changed())
                .await
                .is_err()
        );
    }

    #[test]
    fn explicit_terminality_uses_only_the_fixed_exact_delivery_set() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store);
        let event = signed(&Keys::generate(), "deliver");
        let r1 = relay("wss://one.example");
        let r2 = relay("wss://two.example");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::To(BTreeSet::from([r1.clone(), r2.clone()])),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        assert!(!publication.current().unwrap().is_terminal());
        publications
            .inject_delivery_for_test(
                publication.id(),
                r1.clone(),
                event.id,
                DeliveryState::Accepted,
            )
            .unwrap();
        assert!(!publication.current().unwrap().is_terminal());
        publications
            .inject_delivery_for_test(
                publication.id(),
                r2.clone(),
                event.id,
                DeliveryState::Refused,
            )
            .unwrap();
        let state = publication.current().unwrap();
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
        assert_eq!(
            publications.inject_delivery_for_test(
                publication.id(),
                relay("wss://wrong.example"),
                event.id,
                DeliveryState::Accepted
            ),
            Err(ProgressError::WrongDelivery)
        );
    }

    #[test]
    fn explicit_local_stop_is_terminal_without_all_acceptance() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "stopped");
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        publications
            .inject_delivery_for_test(publication.id(), relay, event.id, DeliveryState::Stopped)
            .unwrap();

        let state = publication.current().unwrap();
        assert!(matches!(
            state.materialization(),
            MaterializationState::Accepted { .. }
        ));
        assert!(matches!(
            state.deliveries().next().unwrap().state(),
            DeliveryState::Stopped
        ));
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[test]
    fn explicit_relay_silence_stays_waiting_and_nonterminal() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "silent");
        let publication = publications
            .publish(PublicationInput::signed(
                event,
                WriteRelays::to([relay("wss://one.example"), relay("wss://two.example")]),
            ))
            .unwrap();
        publications.advance_event_acceptance();

        let state = publication.current().unwrap();
        assert!(
            state
                .deliveries()
                .all(|delivery| delivery.state() == DeliveryState::Waiting)
        );
        assert!(!state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[tokio::test]
    async fn builder_waits_for_its_selected_account_then_signs_once() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, accounts, events).unwrap();
        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "draft"),
                WriteRelays::to([]),
            ))
            .unwrap();
        publications.advance_signing();
        wait_for_materialization(&publication, |state| state.event_id().is_some()).await;
        assert_eq!(publication.current().unwrap().author(), keys.public_key());
        assert!(
            publication
                .current()
                .unwrap()
                .materialization()
                .event_id()
                .is_some()
        );
    }

    #[test]
    fn unsigned_selected_account_without_a_signer_is_not_admitted() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let account = Keys::generate().public_key();
        accounts.add_account(account).unwrap();
        accounts.select_account(account).unwrap();
        let publications = Publications::new(
            store.clone(),
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let before = publications.current();

        let error = match publications.publish(PublicationInput::builder(
            EventBuilder::new(Kind::TextNote, "unsigned without signer"),
            WriteRelays::to([]),
        )) {
            Ok(_) => panic!("unsigned publication without a signer was admitted"),
            Err(error) => error,
        };
        assert!(
            matches!(error, PublishError::NoSigner { account: actual, .. } if actual == account)
        );
        assert_eq!(publications.current(), before);

        let reopened = Publications::new(
            store,
            Accounts::new(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        assert_eq!(reopened.current(), before);
    }

    #[test]
    fn unsigned_selected_account_with_an_unavailable_signer_stays_waiting() {
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner { keys: keys.clone() }))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();

        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "unsigned while unavailable"),
                WriteRelays::to([]),
            ))
            .unwrap();
        publications.advance_signing();
        assert!(matches!(
            publication.current().unwrap().materialization(),
            MaterializationState::WaitingForSigner
        ));
        assert_eq!(publications.current().publications().count(), 1);
    }

    #[tokio::test]
    async fn recovered_unsigned_publication_resumes_on_its_exact_signer_attachment() {
        let store = MemoryPublicationStore::new();
        let keys = Keys::generate();
        let recovered_accounts = Accounts::new();
        recovered_accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        recovered_accounts
            .select_account(keys.public_key())
            .unwrap();
        let initial = Publications::new(
            store.clone(),
            recovered_accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let id = initial
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "recovered draft"),
                WriteRelays::to([]),
            ))
            .unwrap()
            .id();
        assert!(matches!(
            initial.current().publication(id).unwrap().materialization(),
            MaterializationState::WaitingForSigner
        ));
        drop(initial);

        let accounts = Accounts::new();
        accounts.add_account(keys.public_key()).unwrap();
        let publications = Publications::new(
            store,
            accounts.clone(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let publication = publications.publication(id);
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();

        wait_for_materialization(&publication, |state| {
            matches!(state, MaterializationState::Accepted { .. })
        })
        .await;
        assert!(
            publication
                .current()
                .unwrap()
                .materialization()
                .event_id()
                .is_some()
        );
    }

    #[tokio::test]
    async fn delayed_signing_does_not_block_other_progress_or_mutate_a_failed_owner() {
        let accounts = Accounts::new();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let started = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        accounts
            .add_signer(Arc::new(DelayedSigner {
                keys: alice.clone(),
                started: Arc::clone(&started),
                finished: Arc::clone(&finished),
                release: Arc::clone(&release),
            }))
            .unwrap();
        accounts
            .add_signer(Arc::new(LocalSigner::new(bob.clone())))
            .unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();

        let alice_publication = publications
            .publish_as(
                PublicationInput::builder(
                    EventBuilder::new(Kind::TextNote, "alice waits"),
                    WriteRelays::to([]),
                ),
                Some(alice.public_key()),
            )
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !started.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("Alice signing did not start");

        let bob_publication = publications
            .publish_as(
                PublicationInput::builder(
                    EventBuilder::new(Kind::TextNote, "bob proceeds"),
                    WriteRelays::to([]),
                ),
                Some(bob.public_key()),
            )
            .unwrap();
        wait_for_materialization(&bob_publication, |state| {
            matches!(state, MaterializationState::Accepted { .. })
        })
        .await;

        let reader = publications.clone();
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            tokio::task::spawn_blocking(move || reader.current()),
        )
        .await
        .expect("current-state read was blocked by Alice signing")
        .expect("current-state reader panicked");

        publications.fail(StoreFailure::new("injected owner failure"));
        let (released, wake) = &*release;
        *released.lock().expect("delayed signer lock poisoned") = true;
        wake.notify_all();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !finished.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("Alice signing did not finish");
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }

        assert!(matches!(
            alice_publication.condition(),
            PublicationsCondition::Failed(_)
        ));
        assert!(matches!(
            alice_publication.current().unwrap().materialization(),
            MaterializationState::Signing
        ));
    }

    #[test]
    fn empty_explicit_set_is_terminal_only_after_materialization_and_never_all_accepted() {
        let publications = owner(MemoryPublicationStore::new());
        let publication = publications
            .publish(PublicationInput::signed(
                signed(&Keys::generate(), "local"),
                WriteRelays::to([]),
            ))
            .unwrap();
        assert!(!publication.current().unwrap().is_terminal());
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[test]
    fn routed_work_is_never_terminal_and_wrong_event_cannot_settle_a_delivery() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "routed");
        let routed = publications
            .publish(PublicationInput::signed(event.clone(), WriteRelays::Routed))
            .unwrap();
        publications.advance_event_acceptance();
        assert!(!routed.current().unwrap().is_terminal());
        assert!(!routed.current().unwrap().all_destinations_accepted());

        let relay = relay("wss://one.example");
        let explicit = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_event_acceptance();
        assert_eq!(
            publications.inject_delivery_for_test(
                explicit.id(),
                relay,
                EventId::from_byte_array([7; EventId::LEN]),
                DeliveryState::Accepted
            ),
            Err(ProgressError::WrongDelivery),
        );
        assert!(!explicit.current().unwrap().is_terminal());
    }

    #[tokio::test]
    async fn settled_routed_work_acquires_a_later_destination_without_becoming_terminal() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "routed acquisition");
        let relay = relay("wss://later.example");
        let route = TestRoute::new([AcquiredDestination::new(relay.clone())]);
        publications.install_routing(route.routing());
        let publication = publications
            .publish(PublicationInput::signed(event.clone(), WriteRelays::Routed))
            .unwrap();
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        let delivery = state.deliveries().next().unwrap();
        assert_eq!(delivery.relay(), &relay);
        assert_eq!(delivery.state(), DeliveryState::Waiting);
        assert_eq!(publications.current().test_pending_sends().len(), 1);
        publications
            .inject_delivery_for_test(publication.id(), relay, event.id, DeliveryState::Accepted)
            .unwrap();
        assert!(publications.current().test_pending_sends().is_empty());
        assert!(!publication.current().unwrap().is_terminal());
    }

    #[tokio::test]
    async fn route_acquires_reasons_before_acceptance_and_keeps_one_delivery_per_relay() {
        let accounts = Accounts::new();
        let author = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner {
                keys: author.clone(),
            }))
            .unwrap();
        accounts.select_account(author.public_key()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let r1 = relay("wss://r1.example");
        let r2 = relay("wss://r2.example");
        let route = TestRoute::new([AcquiredDestination::new(r1.clone())]);
        publications.install_routing(route.routing());
        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "route before signing"),
                WriteRelays::Routed,
            ))
            .unwrap();
        let first_route = publication
            .route()
            .expect("implicit publication has a route");
        assert_eq!(
            first_route.snapshot().id(),
            publication
                .route()
                .expect("same retained route")
                .snapshot()
                .id()
        );
        assert_eq!(publication.current().unwrap().destinations().count(), 1);
        assert_eq!(publication.current().unwrap().deliveries().count(), 0);
        assert!(publications.current().test_pending_sends().is_empty());

        route.set([
            AcquiredDestination::new(r1.clone()),
            AcquiredDestination::new(r2.clone()),
        ]);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let state = publication.current().unwrap();
                if state.destinations().count() == 2 {
                    assert_eq!(state.deliveries().count(), 0);
                    assert!(
                        state
                            .destinations()
                            .any(|destination| destination.relay() == &r1)
                    );
                    return;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("route update was not acquired");
        accounts
            .add_signer(Arc::new(LocalSigner::new(author.clone())))
            .unwrap();
        wait_for_materialization(&publication, |state| {
            matches!(state, MaterializationState::Accepted { .. })
        })
        .await;
        assert_eq!(publication.current().unwrap().deliveries().count(), 2);
        assert_eq!(publications.current().test_pending_sends().len(), 2);
    }

    #[tokio::test]
    async fn recovery_rebuilds_routes_without_losing_acquired_or_completed_delivery() {
        let store = MemoryPublicationStore::new();
        let first = owner(store.clone());
        let fallback = relay("wss://fallback.example");
        let ordinary = relay("wss://ordinary.example");
        let fallback_route = TestRoute::new([AcquiredDestination::new(fallback.clone())]);
        first.install_routing(fallback_route.routing());
        let event = signed(&Keys::generate(), "rebuild discovery");
        let id = first
            .publish(PublicationInput::signed(event.clone(), WriteRelays::Routed))
            .unwrap()
            .id();
        first.advance_event_acceptance();
        first
            .inject_delivery_for_test(id, fallback.clone(), event.id, DeliveryState::Accepted)
            .unwrap();

        let reopened = owner(store);
        let ordinary_route = TestRoute::new([AcquiredDestination::new(ordinary.clone())]);
        reopened.install_routing(ordinary_route.routing());
        let state = reopened.publication(id).current().unwrap();
        assert_eq!(state.destinations().count(), 2);
        assert!(
            state
                .deliveries()
                .any(|delivery| delivery.relay() == &fallback
                    && delivery.state() == DeliveryState::Accepted)
        );
        assert_eq!(reopened.current().test_pending_sends().len(), 1);
        assert_eq!(reopened.current().test_pending_sends()[0].relay, ordinary);
        assert!(!state.is_terminal());
    }

    #[tokio::test]
    async fn failed_route_acquisition_never_exposes_an_unconfirmed_send() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let route = TestRoute::new([]);
        publications.install_routing(route.routing());
        let event = signed(&Keys::generate(), "unconfirmed route acquisition");
        let publication = publications
            .publish(PublicationInput::signed(event, WriteRelays::Routed))
            .unwrap();
        publications.advance_event_acceptance();
        assert!(publications.current().test_pending_sends().is_empty());

        let relay = relay("wss://unconfirmed.example");
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "lost route acquisition acknowledgement",
        )));
        route.set([AcquiredDestination::new(relay)]);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !matches!(publication.condition(), PublicationsCondition::Failed(_)) {
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("failed route acquisition was not observed");

        assert!(matches!(
            publication.condition(),
            PublicationsCondition::Failed(error)
                if error.to_string() == "lost route acquisition acknowledgement"
        ));
        assert!(
            publication
                .current()
                .unwrap()
                .destinations()
                .next()
                .is_none()
        );
        assert!(publications.current().test_pending_sends().is_empty());
    }

    #[test]
    fn dropping_a_handle_does_not_cancel_its_durable_publication() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "retained");
        let relay = relay("wss://one.example");
        let id = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap()
            .id();

        publications.advance_event_acceptance();
        let reopened = publications.publication(id);
        assert!(reopened.current().is_some());
        assert_eq!(publications.current().test_pending_sends().len(), 1);
        publications
            .inject_delivery_for_test(id, relay, event.id, DeliveryState::Accepted)
            .unwrap();
        assert!(reopened.current().unwrap().is_terminal());
    }

    #[test]
    fn repeated_signed_bytes_create_independent_publications_and_demands() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "same bytes");
        let relay = relay("wss://one.example");
        let first = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        let second = publications
            .publish(PublicationInput::signed(
                event.clone(),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        assert_ne!(first.id(), second.id());
        publications.advance_event_acceptance();
        assert_eq!(publications.current().test_pending_sends().len(), 2);
        publications
            .inject_delivery_for_test(first.id(), relay, event.id, DeliveryState::Accepted)
            .unwrap();
        assert!(first.current().unwrap().is_terminal());
        assert!(!second.current().unwrap().is_terminal());
    }

    #[tokio::test]
    async fn replaceable_race_keeps_the_original_publication_to_one_event_id() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, accounts, events.clone()).unwrap();
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::Metadata, "first update")
                    .custom_created_at(Timestamp::from_secs(1)),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_signing();
        publications.advance_signing();
        wait_for_materialization(&publication, |state| state.event_id().is_some()).await;
        let first_id = publication
            .current()
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();
        let winner = EventBuilder::new(Kind::Metadata, "newer winner")
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap();
        events.accept(winner.clone(), None).unwrap();
        publications.advance_event_acceptance();

        let state = publication.current().unwrap();
        assert_eq!(state.materialization().event_id(), Some(first_id));
        assert_eq!(
            publications.current().test_pending_sends()[0].event().id,
            first_id
        );
        assert_eq!(
            events.current().unwrap().winner(&EventCoordinate {
                author: keys.public_key(),
                kind: Kind::Metadata,
                identifier: String::new(),
            }),
            Some(winner.id)
        );
        publications
            .inject_delivery_for_test(publication.id(), relay, first_id, DeliveryState::Accepted)
            .unwrap();
        assert!(publication.current().unwrap().is_terminal());
    }

    #[tokio::test]
    async fn concurrent_replaceable_updates_keep_independent_ids_and_deliveries() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, accounts, events.clone()).unwrap();
        let relay = relay("wss://one.example");
        let first = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::Metadata, "first")
                    .custom_created_at(Timestamp::from_secs(1)),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        let second = publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::Metadata, "second")
                    .custom_created_at(Timestamp::from_secs(2)),
                WriteRelays::to([relay.clone()]),
            ))
            .unwrap();
        publications.advance_signing();
        publications.advance_signing();
        wait_for_materialization(&first, |state| state.event_id().is_some()).await;
        wait_for_materialization(&second, |state| state.event_id().is_some()).await;
        publications.advance_event_acceptance();
        let first_event = first
            .current()
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();
        let second_event = second
            .current()
            .unwrap()
            .materialization()
            .event_id()
            .unwrap();

        assert_ne!(first.id(), second.id());
        assert_ne!(first_event, second_event);
        assert_eq!(publications.current().test_pending_sends().len(), 2);
        assert_eq!(
            events.current().unwrap().winner(&EventCoordinate {
                author: keys.public_key(),
                kind: Kind::Metadata,
                identifier: String::new(),
            }),
            Some(second_event)
        );
        publications
            .inject_delivery_for_test(first.id(), relay, first_event, DeliveryState::Accepted)
            .unwrap();
        assert!(first.current().unwrap().is_terminal());
        assert!(!second.current().unwrap().is_terminal());
    }

    #[derive(Clone)]
    struct CommitThenIndeterminateStore(MemoryPublicationStore);

    impl PublicationStore for CommitThenIndeterminateStore {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.0.read()
        }
        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            assert!(matches!(self.0.commit(next), StoreCommit::Committed));
            StoreCommit::Indeterminate(StoreFailure::new("lost commit acknowledgement"))
        }
    }

    #[test]
    fn indeterminate_acceptance_may_reappear_only_after_reconstruction() {
        let durable = MemoryPublicationStore::new();
        let store = CommitThenIndeterminateStore(durable.clone());
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(store, Accounts::new(), events).unwrap();
        let error = match publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "maybe"),
            WriteRelays::to([]),
        )) {
            Err(error) => error,
            Ok(_) => panic!("must report uncertainty"),
        };
        let PublishError::Indeterminate { id, .. } = error else {
            panic!("expected indeterminate")
        };
        assert!(publications.current().publication(id).is_none());
        drop(publications);

        let recovered_events = Events::new(MemoryEventStore::new()).unwrap();
        let recovered = Publications::new(durable, Accounts::new(), recovered_events).unwrap();
        assert!(recovered.current().publication(id).is_some());
    }

    #[test]
    fn indeterminate_acceptance_may_be_absent_after_reconstruction() {
        let durable = MemoryPublicationStore::new();
        durable.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "lost commit acknowledgement",
        )));
        let publications = owner(durable.clone());
        let error = publications.publish(PublicationInput::signed(
            signed(&Keys::generate(), "maybe absent"),
            WriteRelays::to([]),
        ));
        let Err(PublishError::Indeterminate { id, .. }) = error else {
            panic!("must report uncertainty")
        };
        assert!(publications.current().publication(id).is_none());
        drop(publications);

        let recovered = owner(durable);
        assert!(recovered.current().publication(id).is_none());
    }

    #[tokio::test]
    async fn publication_storage_omits_router_policy_metadata() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let author = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner {
                keys: author.clone(),
            }))
            .unwrap();
        accounts.select_account(author.public_key()).unwrap();
        let publications = Publications::new(
            store.clone(),
            accounts,
            Events::new(MemoryEventStore::new()).unwrap(),
        )
        .unwrap();
        let route = TestRoute::new([AcquiredDestination::new(relay("wss://destination.example"))]);
        publications.install_routing(route.routing());
        publications
            .publish(PublicationInput::builder(
                EventBuilder::new(Kind::TextNote, "encoding"),
                WriteRelays::Routed,
            ))
            .unwrap();

        let encoded = encode_store_state(&store.read().unwrap()).unwrap();
        let wire: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        assert!(
            wire["publications"][0]["destinations"][0]
                .get("reasons")
                .is_none()
        );
    }
}
