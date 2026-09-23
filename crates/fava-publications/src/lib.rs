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

use fava_accounts::{Accounts, SigningRequest};
use fava_event_model::{EventRecord, Source, VerifiedEvent, VerifyEventError};
use fava_events::{AcceptError, Events};
use fava_relay::Sent;
use fava_relay_pools::RelayPool;
use fava_routing::{Route, RouteRequest, Routing};
use nostr::prelude::{
    Event, EventBuilder, EventId, FinalizeUnsignedEvent, Kind, PublicKey, RelayUrl, Signature, Tag,
    Tags, Timestamp, UnsignedEvent,
};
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

/// The builder or complete event supplied at the publication-call boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventInput {
    Builder(EventBuilder),
    Event(Event),
}

impl From<EventBuilder> for EventInput {
    fn from(event: EventBuilder) -> Self {
        Self::Builder(event)
    }
}

impl From<Event> for EventInput {
    fn from(event: Event) -> Self {
        Self::Event(event)
    }
}

fn has_zero_signature(event: &Event) -> bool {
    event.sig == Signature::from_byte_array([0; 64])
}

fn placeholder_event(mut unsigned: UnsignedEvent) -> Event {
    Event::new(
        unsigned.id(),
        unsigned.pubkey,
        unsigned.created_at,
        unsigned.kind,
        unsigned.tags,
        unsigned.content,
        Signature::from_byte_array([0; 64]),
    )
}

fn signing_builder(event: &Event) -> EventBuilder {
    EventBuilder {
        kind: event.kind,
        tags: event.tags.clone(),
        content: event.content.clone(),
        created_at: Some(event.created_at),
    }
}

/// A complete event target plus its only justified relay information.
/// Multiple factual occurrences intentionally do not choose a preferred relay;
/// callers may supply one explicit hint instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTarget {
    event: Event,
    relay_hint: Option<RelayUrl>,
}

impl EventTarget {
    /// Builds a reference from one event record.
    ///
    /// When the record has exactly one relay source, that relay becomes the hint.
    pub fn from_record(record: &EventRecord) -> Self {
        let mut relays = record.sources().iter().filter_map(|source| match source {
            Source::Relay(relay) => Some(relay),
            Source::Local => None,
        });
        let first = relays.next().cloned();
        Self {
            event: record.event().clone(),
            relay_hint: first.filter(|_| relays.next().is_none()),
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

    /// Returns the referenced event.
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

/// A complete target whose canonical id and signature are safe to embed in
/// repost content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepostTarget(EventTarget);

impl TryFrom<EventTarget> for RepostTarget {
    type Error = VerifyEventError;

    fn try_from(target: EventTarget) -> Result<Self, Self::Error> {
        VerifiedEvent::new(target.event.clone())?;
        Ok(Self(target))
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
    target: EventTarget,
    marker: Option<ThreadMarker>,
}

impl EventReference {
    /// Creates an unmarked reference to an event.
    ///
    /// # Arguments
    ///
    /// * `target` - The event and optional relay hint to encode.
    pub fn new(target: EventTarget) -> Self {
        Self {
            target,
            marker: None,
        }
    }

    /// Creates a NIP-10 root or reply reference to an event.
    ///
    /// # Arguments
    ///
    /// * `target` - The event and optional relay hint to encode.
    /// * `marker` - Whether the target is the thread root or reply parent.
    pub fn marked(target: EventTarget, marker: ThreadMarker) -> Self {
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

fn marked_event_tag(target: &EventTarget, marker: ThreadMarker) -> Tag {
    tag([
        "e".to_owned(),
        target.event.id.to_string(),
        target.relay_or_empty(),
        marker.as_str().to_owned(),
        target.event.pubkey.to_hex(),
    ])
}

fn comment_event_tag(target: &EventTarget, upper: bool) -> Tag {
    tag([
        if upper { "E" } else { "e" }.to_owned(),
        target.event.id.to_string(),
        target.relay_or_empty(),
        target.event.pubkey.to_hex(),
    ])
}

fn comment_coordinate_tag(target: &EventTarget, upper: bool) -> Result<Tag, ConstructionError> {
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

fn comment_author_tag(target: &EventTarget, upper: bool) -> Tag {
    tag([
        if upper { "P" } else { "p" }.to_owned(),
        target.event.pubkey.to_hex(),
        target.relay_or_empty(),
    ])
}

/// Construct a reply with all thread facts derived from one event target.
/// Callers only set content on the returned ordinary builder.
pub fn reply(target: &EventTarget) -> Result<EventBuilder, ConstructionError> {
    if target.event.kind == Kind::TextNote {
        return text_reply(target);
    }
    comment_reply(target)
}

fn text_reply(target: &EventTarget) -> Result<EventBuilder, ConstructionError> {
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

fn comment_reply(target: &EventTarget) -> Result<EventBuilder, ConstructionError> {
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
pub fn repost(target: &RepostTarget) -> Result<EventBuilder, ConstructionError> {
    let target = &target.0;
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

/// The event of one accepted routed publication, fixed for routing. Routers
/// receive it whole and read recipients from its `p` tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedPublicationDescription {
    author: PublicKey,
    kind: Kind,
    tags: Tags,
    content: String,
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

    /// Returns the event content fixed for routing.
    pub fn content(&self) -> &str {
        &self.content
    }
}

/// Resolved relay work and account selection for one publication.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PublishOptions {
    pub relay_work: bool,
    pub on_relays: BTreeSet<RelayUrl>,
    pub routing: bool,
    pub account: Option<PublicKey>,
}

impl Default for PublishOptions {
    fn default() -> Self {
        Self {
            relay_work: true,
            on_relays: BTreeSet::new(),
            routing: true,
            account: None,
        }
    }
}

/// Why a publication's event will not be delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicationError {
    /// Signing failed; the message is the signer's or says what it returned.
    Signing(String),
    /// Events refused the event or could not store it.
    Event(String),
}

impl fmt::Display for PublicationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signing(message) => write!(f, "signing failed: {message}"),
            Self::Event(message) => write!(f, "event refused: {message}"),
        }
    }
}

impl std::error::Error for PublicationError {}

/// Where a publication's event is. Private: it lets a restart resume signing
/// or acceptance where it stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Progress {
    /// Waiting for the signer, or signing.
    Signing,
    /// The event exists; Events has not accepted it yet.
    Accepting,
    /// Events accepted the event.
    Accepted,
    Failed(PublicationError),
}

/// Complete durable state of one publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationState {
    id: PublicationId,
    author: PublicKey,
    routing: bool,
    stopped: bool,
    event: Event,
    progress: Progress,
    destinations: BTreeSet<RelayUrl>,
    answers: BTreeMap<RelayUrl, Sent>,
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
    /// Reports whether this publication may acquire routed destinations.
    pub fn routing(&self) -> bool {
        self.routing
    }
    /// Returns the event retained from admission onward.
    pub fn event(&self) -> &Event {
        &self.event
    }
    /// Returns why the event will not be delivered, if signing or the event
    /// failed.
    pub fn error(&self) -> Option<&PublicationError> {
        match &self.progress {
            Progress::Failed(error) => Some(error),
            _ => None,
        }
    }
    /// The accepted event's id, once Events accepted it.
    fn accepted_id(&self) -> Option<EventId> {
        matches!(self.progress, Progress::Accepted).then_some(self.event.id)
    }
    /// Iterates every durably acquired relay destination.
    pub fn destinations(&self) -> impl Iterator<Item = &RelayUrl> {
        self.destinations.iter()
    }

    /// Iterates the relay answers that actually exist.
    pub fn answers(&self) -> impl Iterator<Item = (&RelayUrl, &Sent)> {
        self.answers.iter()
    }

    /// Returns one relay's answer, or `None` while it remains unanswered.
    pub fn answer(&self, relay: &RelayUrl) -> Option<&Sent> {
        self.answers.get(relay)
    }

    /// The immutable discovery description for implicit delivery. Explicit
    /// publications do not create a Route and therefore expose no description.
    pub fn routed_description(&self) -> Option<RoutedPublicationDescription> {
        (self.routing && !self.stopped).then(|| RoutedPublicationDescription {
            author: self.author,
            kind: self.event.kind,
            tags: self.event.tags.clone(),
            content: self.event.content.clone(),
        })
    }

    /// True only for a closed destination set whose publication was stopped,
    /// whose event failed, or whose relays have all answered.
    pub fn is_terminal(&self) -> bool {
        if self.routing && !self.stopped {
            return false;
        }
        if self.stopped {
            return true;
        }
        if self.error().is_some() {
            return true;
        }
        if self.accepted_id().is_none() {
            return false;
        }
        self.destinations
            .iter()
            .all(|relay| self.answers.contains_key(relay))
    }

    /// Stronger than terminality: a non-empty explicit set all accepted the
    /// exact event.
    pub fn all_destinations_accepted(&self) -> bool {
        if self.routing {
            return false;
        }
        if self.accepted_id().is_none() {
            return false;
        }
        !self.destinations.is_empty()
            && self
                .destinations
                .iter()
                .all(|relay| matches!(self.answers.get(relay), Some(Sent::Accepted { .. })))
    }
}

/// Whether the owner still takes transitions. Private: a call that needs a
/// write after a store failure or shutdown returns the error instead.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Condition {
    Running,
    Failed(StoreFailure),
    Closed,
}

/// An immutable complete level of retained publication state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationsSnapshot {
    revision: u64,
    publications: Arc<BTreeMap<PublicationId, PublicationState>>,
}

impl PublicationsSnapshot {
    /// Returns the revision for this complete owner level.
    pub fn revision(&self) -> u64 {
        self.revision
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
        self.publications
            .values()
            .flat_map(|publication| {
                if publication.accepted_id().is_none() {
                    return Vec::new();
                }
                if publication.stopped {
                    return Vec::new();
                }
                let event = publication.event.clone();
                publication
                    .destinations
                    .iter()
                    .filter(|relay| !publication.answers.contains_key(*relay))
                    .map(move |relay| TestSendDemand {
                        relay: relay.clone(),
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
    fn snapshot(&self) -> PublicationsSnapshot {
        PublicationsSnapshot {
            revision: self.revision,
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

struct Inner<P: PublicationStore> {
    store: P,
    accounts: Accounts,
    events: Events,
    state: Mutex<PublicationStoreState>,
    condition: Mutex<Condition>,
    signal: watch::Sender<u64>,
    publication_signals: Mutex<BTreeMap<PublicationId, watch::Sender<u64>>>,
    transition: Mutex<()>,
    signing: Mutex<BTreeMap<PublicationId, SigningWork>>,
    relays: Mutex<Option<RelayPool>>,
    /// One task per waiting delivery, awaiting the relay's answer.
    sends: Mutex<BTreeMap<(PublicationId, RelayUrl), tokio::task::AbortHandle>>,
    routing: Mutex<Option<Routing>>,
    routes: Mutex<BTreeMap<PublicationId, Route>>,
    route_tasks: Mutex<BTreeMap<PublicationId, tokio::task::AbortHandle>>,
    observer_shutdown: watch::Sender<bool>,
    tasks: TaskTracker,
    #[cfg(test)]
    admission_commit_pause: Mutex<Option<TransitionPause>>,
    #[cfg(test)]
    route_install_pause: Mutex<Option<TransitionPause>>,
    #[cfg(test)]
    notification_pause: Mutex<Option<TransitionPause>>,
}

struct SigningWork {
    request: SigningRequest,
    task: tokio::task::AbortHandle,
}

#[cfg(test)]
struct TransitionPause {
    entered: std::sync::mpsc::Sender<bool>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl<P: PublicationStore> Drop for Inner<P> {
    fn drop(&mut self) {
        self.observer_shutdown.send_replace(true);
        self.tasks.close();
    }
}

/// The sole owner of accepted publication intent and delivery progress.
#[derive(Clone)]
pub struct Publications<P: PublicationStore> {
    inner: Arc<Inner<P>>,
}

impl<P: PublicationStore> Publications<P> {
    /// Creates Publications over an explicit Events owner.
    ///
    /// # Arguments
    ///
    /// * `store` - The complete-state persistence owner.
    /// * `accounts` - The account and signer owner.
    /// * `events` - The sole event-acceptance owner.
    pub fn new(store: P, accounts: Accounts, events: Events) -> Result<Self, StoreFailure> {
        let state = store.read()?;
        let (signal, _) = watch::channel(state.revision);
        let publication_signals = state
            .publications
            .keys()
            .copied()
            .map(|id| (id, watch::channel(state.revision).0))
            .collect();
        let (observer_shutdown, _) = watch::channel(false);
        let publications = Self {
            inner: Arc::new(Inner {
                store,
                accounts,
                events,
                state: Mutex::new(state),
                condition: Mutex::new(Condition::Running),
                signal,
                publication_signals: Mutex::new(publication_signals),
                transition: Mutex::new(()),
                signing: Mutex::new(BTreeMap::new()),
                relays: Mutex::new(None),
                sends: Mutex::new(BTreeMap::new()),
                routing: Mutex::new(None),
                routes: Mutex::new(BTreeMap::new()),
                route_tasks: Mutex::new(BTreeMap::new()),
                observer_shutdown,
                tasks: TaskTracker::new(),
                #[cfg(test)]
                admission_commit_pause: Mutex::new(None),
                #[cfg(test)]
                route_install_pause: Mutex::new(None),
                #[cfg(test)]
                notification_pause: Mutex::new(None),
            }),
        };
        publications.start_progress_observer();
        Ok(publications)
    }

    /// Returns the complete current Publications level.
    pub fn current(&self) -> PublicationsSnapshot {
        self.inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .snapshot()
    }

    /// Subscribes to changes; reread `current` after each wake.
    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.inner.signal.subscribe()
    }

    /// Stops admission immediately, preserving durable intent and any Failed
    /// fact. Await the returned future for observer and started signing-job
    /// teardown. Owner/Publication/store clones still retain storage afterward.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<P> {
        let (routing, routes, route_tasks, relays, sends, signing) = {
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
            if matches!(*condition, Condition::Running) {
                *condition = Condition::Closed;
            }
            self.close_publication_signals_locked();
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
            let route_tasks = std::mem::take(
                &mut *self
                    .inner
                    .route_tasks
                    .lock()
                    .expect("Publications route-task lock poisoned"),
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
            (routing, routes, route_tasks, relays, sends, signing)
        };
        self.inner.observer_shutdown.send_replace(true);
        drop(routing);
        drop(routes);
        for task in route_tasks.into_values() {
            task.abort();
        }
        for send in sends.into_values() {
            send.abort();
        }
        for work in signing.into_values() {
            work.task.abort();
            drop(work.request);
        }
        drop(relays);
        self.inner.tasks.close();
        self.notify_changed(true);
        let tasks = self.inner.tasks.clone();
        async move { tasks.wait().await }
    }

    /// Installs the relay pool deliveries are sent through. Existing durable
    /// waiting deliveries start without an application worker.
    pub fn install_relays(&self, relays: RelayPool) {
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
    pub fn publication(&self, id: PublicationId) -> Publication<P> {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        let receiver = {
            let revision = self.current().revision();
            let running = matches!(
                *self
                    .inner
                    .condition
                    .lock()
                    .expect("Publications lock poisoned"),
                Condition::Running
            );
            if running {
                self.inner
                    .publication_signals
                    .lock()
                    .expect("Publications signal lock poisoned")
                    .entry(id)
                    .or_insert_with(|| watch::channel(revision).0)
                    .subscribe()
            } else {
                let (closed, receiver) = watch::channel(revision);
                drop(closed);
                receiver
            }
        };
        let last_reported_revision = *receiver.borrow();
        Publication {
            publications: self.clone(),
            id,
            last_reported_revision: AtomicU64::new(last_reported_revision),
            receiver,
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

    fn stop(&self, id: PublicationId) -> Result<(), ProgressError> {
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
        if publication.stopped {
            return Ok(());
        }
        publication.stopped = true;
        let (result, changed) = self.commit_progress(next, id);
        if result.is_err() {
            drop(_transition);
            self.notify_changed(changed);
            return result;
        }

        let route = self
            .inner
            .routes
            .lock()
            .expect("Publications lock poisoned")
            .remove(&id);
        let route_task = self
            .inner
            .route_tasks
            .lock()
            .expect("Publications route-task lock poisoned")
            .remove(&id);
        let signing = self
            .inner
            .signing
            .lock()
            .expect("Publications signing lock poisoned")
            .remove(&id);
        let mut sends = self
            .inner
            .sends
            .lock()
            .expect("Publications send lock poisoned");
        let send_keys = sends
            .keys()
            .filter(|(publication, _)| *publication == id)
            .cloned()
            .collect::<Vec<_>>();
        let send_tasks = send_keys
            .into_iter()
            .filter_map(|key| sends.remove(&key))
            .collect::<Vec<_>>();
        drop(sends);
        drop(_transition);

        drop(route);
        if let Some(task) = route_task {
            task.abort();
        }
        if let Some(work) = signing {
            work.task.abort();
            drop(work.request);
        }
        for task in send_tasks {
            task.abort();
        }
        self.notify_changed(changed);
        Ok(())
    }

    /// Accepts a new publication using resolved relay work and account selection.
    ///
    /// Returns [`PublishError::NoDeliveryPath`] when relay work is disabled or
    /// when no relay is set and routing is off. The attempted id is allocated
    /// first and names nothing retained.
    ///
    /// # Arguments
    ///
    /// * `event` - The event or builder to normalize and retain.
    /// * `options` - The already resolved relay work and account.
    pub fn publish(
        &self,
        event: impl Into<EventInput>,
        options: PublishOptions,
    ) -> Result<Publication<P>, PublishError> {
        let id = PublicationId::new();
        if !options.relay_work || (options.on_relays.is_empty() && !options.routing) {
            return Err(PublishError::NoDeliveryPath { id });
        }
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
            Condition::Running => {}
            Condition::Failed(error) => return Err(PublishError::Failed { id, error }),
            Condition::Closed => return Err(PublishError::Closed { id }),
        }
        let input = event.into();
        let accounts = self.inner.accounts.snapshot();
        let (event, progress) = match input {
            EventInput::Event(event) => {
                let author = event.pubkey;
                if has_zero_signature(&event)
                    && accounts
                        .account(author)
                        .and_then(|account| account.signer_availability())
                        .is_none()
                {
                    return Err(PublishError::NoSigner {
                        id,
                        account: author,
                    });
                }
                let progress = if has_zero_signature(&event) {
                    Progress::Signing
                } else {
                    Progress::Accepting
                };
                (event, progress)
            }
            EventInput::Builder(mut builder) => {
                let author = options
                    .account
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
                if builder.created_at.is_none() {
                    // Fix time before finalizing the id so signing and restart
                    // can only replace the placeholder signature.
                    builder.created_at = Some(Timestamp::now());
                }
                (
                    placeholder_event(builder.finalize_unsigned(author)),
                    Progress::Signing,
                )
            }
        };
        let author = event.pubkey;
        let mut next = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .clone();
        let destinations = options.on_relays;
        let routing = options.routing;
        next.revision += 1;
        next.publications.insert(
            id,
            PublicationState {
                id,
                author,
                routing,
                stopped: false,
                event,
                progress,
                destinations,
                answers: BTreeMap::new(),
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
                let revision = next.revision;
                *self.inner.state.lock().expect("Publications lock poisoned") = next;
                self.publish_publication_revision_locked(id, revision);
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
    fn pause_after_next_successful_admission_commit(&self, pause: TransitionPause) {
        *self
            .inner
            .admission_commit_pause
            .lock()
            .expect("Publications lock poisoned") = Some(pause);
    }

    /// Consume current Accounts availability once.  It never signs a supplied
    /// event and it never retries a failed one.
    pub fn advance_signing(&self) {
        let ids: Vec<_> = self
            .current()
            .publications()
            .filter(|publication| publication.progress == Progress::Signing && !publication.stopped)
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
                publication.progress == Progress::Accepting && !publication.stopped
            })
            .map(PublicationState::id)
            .collect();
        for id in ids {
            self.accept_one(id);
        }
    }

    /// Records the relay's first answer.
    fn record_relay_outcome(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        event_id: EventId,
        answer: Sent,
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
        if publication.stopped {
            return Ok(());
        }
        if publication.event.id != event_id || !publication.destinations.contains(&relay) {
            return Err(ProgressError::WrongDelivery);
        }
        if publication.answers.contains_key(&relay) {
            return Ok(());
        }
        publication.answers.insert(relay, answer);
        let (result, changed) = self.commit_progress(next, id);
        drop(_transition);
        self.notify_changed(changed);
        result
    }

    /// Unit-test-only state injection for persistence transition coverage. The
    /// production API accepts relay-owned outcomes exclusively.
    #[cfg(test)]
    fn inject_answer_for_test(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        event_id: EventId,
        answer: impl Into<Option<Sent>>,
    ) -> Result<(), ProgressError> {
        if let Some(answer) = answer.into() {
            return self.record_relay_outcome(id, relay, event_id, answer);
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
        let Some(publication) = next.publications.get_mut(&id) else {
            return Err(ProgressError::UnknownPublication(id));
        };
        if publication.event.id != event_id || !publication.destinations.contains(&relay) {
            return Err(ProgressError::WrongDelivery);
        }
        if publication.answers.remove(&relay).is_none() {
            return Ok(());
        }
        let (result, changed) = self.commit_progress(next, id);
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
            if publication.stopped {
                return None;
            }
            let event_id = publication.accepted_id()?;
            let event = publication.event.clone();
            (event.id == event_id).then(|| {
                let destinations = publication
                    .destinations
                    .iter()
                    .filter(|relay| !publication.answers.contains_key(*relay))
                    .cloned()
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

    fn start_send(&self, id: PublicationId, relay: RelayUrl, event: Event, relays: RelayPool) {
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return;
        }
        let key = (id, relay.clone());
        let mut sends = self
            .inner
            .sends
            .lock()
            .expect("Publications send lock poisoned");
        if sends.contains_key(&key) {
            return;
        }
        // A send's task records the answer before it leaves `sends`.
        let still_waiting = self.current().publication(id).is_some_and(|publication| {
            !publication.stopped
                && publication.event.id == event.id
                && publication.destinations.contains(&relay)
                && !publication.answers.contains_key(&relay)
        });
        if !still_waiting {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let event_id = event.id;
        // The relay writes the event again after a dropped connection or a
        // silent relay; only its answer ends this.
        let relay_handle = relays.relay(relay);
        let sent = relay_handle.send(event);
        let inner = Arc::downgrade(&self.inner);
        let task = self.inner.tasks.track_future({
            let key = key.clone();
            async move {
                let answer = sent.await;
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                let publications = Publications { inner };
                let outcome = answer.map(|answer| {
                    publications.record_relay_outcome(key.0, key.1.clone(), event_id, answer)
                });
                match outcome {
                    Some(Err(
                        ProgressError::Closed
                        | ProgressError::Failed(_)
                        | ProgressError::UnknownPublication(_)
                        | ProgressError::WrongDelivery
                        | ProgressError::NotRouted,
                    )) => {
                        publications
                            .inner
                            .sends
                            .lock()
                            .expect("Publications send lock poisoned")
                            .remove(&key);
                        return;
                    }
                    None | Some(Ok(())) => {}
                }
                publications
                    .inner
                    .sends
                    .lock()
                    .expect("Publications send lock poisoned")
                    .remove(&key);
            }
        });
        sends.insert(key, runtime.spawn(task).abort_handle());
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
            description.content(),
        ));
        #[cfg(test)]
        self.pause_after_next_route_build();
        let installed = {
            let _transition = self
                .inner
                .transition
                .lock()
                .expect("Publications lock poisoned");
            if self.ensure_running().is_err() {
                return;
            }
            let route_is_current = self
                .inner
                .state
                .lock()
                .expect("Publications lock poisoned")
                .publications
                .get(&id)
                .is_some_and(|publication| publication.routing && !publication.stopped);
            if !route_is_current {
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
        if self.consume_route(id, &route).is_err() {
            return;
        }
        self.observe_route(id, route);
    }

    #[cfg(test)]
    fn pause_after_next_route_build(&self) {
        let pause = self
            .inner
            .route_install_pause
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
    fn pause_after_next_route_build_with(&self, pause: TransitionPause) {
        *self
            .inner
            .route_install_pause
            .lock()
            .expect("Publications lock poisoned") = Some(pause);
    }

    fn observe_route(&self, id: PublicationId, route: Route) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut live = route.live();
        let mut shutdown = self.inner.observer_shutdown.subscribe();
        let inner = Arc::downgrade(&self.inner);
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return;
        }
        let route_is_current = self
            .inner
            .state
            .lock()
            .expect("Publications lock poisoned")
            .publications
            .get(&id)
            .is_some_and(|publication| publication.routing && !publication.stopped);
        if !route_is_current {
            return;
        }
        let mut route_tasks = self
            .inner
            .route_tasks
            .lock()
            .expect("Publications route-task lock poisoned");
        if route_tasks.contains_key(&id) {
            return;
        }
        let task = self.inner.tasks.track_future(async move {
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
                if publications.consume_route(id, &route).is_err() {
                    return;
                }
            }
        });
        route_tasks.insert(id, runtime.spawn(task).abort_handle());
    }

    fn consume_route(&self, id: PublicationId, route: &Route) -> Result<(), ProgressError> {
        let destinations = route
            .snapshot()
            .destinations()
            .iter()
            .map(|destination| destination.relay().clone())
            .collect();
        self.acquire_route_destinations(id, &destinations)
    }

    /// Atomically commits a complete Route level before it may create send
    /// demand. This is deliberately owner-local; callers cannot add a routed
    /// relay outside the retained route relationship.
    fn acquire_route_destinations(
        &self,
        id: PublicationId,
        destinations: &BTreeSet<RelayUrl>,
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
        if !publication.routing || publication.stopped {
            return Err(ProgressError::NotRouted);
        }
        let mut changed = false;
        for destination in destinations {
            changed |= publication.destinations.insert(destination.clone());
        }
        if !changed {
            return Ok(());
        }
        let (result, changed) = self.commit_progress(next, id);
        drop(_transition);
        self.notify_changed(changed);
        self.ensure_sends(id);
        result
    }

    fn start_progress_observer(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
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
                    changed = publications_changed.changed() => if changed.is_err() { return; },
                    _ = shutdown.changed() => return,
                }
            }
            })
            };
        runtime.spawn(task);
    }

    fn sign_one(&self, id: PublicationId) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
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
        let (builder, author) = {
            let state = self.inner.state.lock().expect("Publications lock poisoned");
            let Some(publication) = state.publications.get(&id) else {
                return;
            };
            if publication.progress != Progress::Signing || publication.stopped {
                return;
            }
            if !has_zero_signature(&publication.event) {
                return;
            }
            (signing_builder(&publication.event), publication.author)
        };
        let request = self.inner.accounts.wait_and_sign(builder, author);
        // Establish the wake cursor before the first reread. Accounts may
        // complete immediately after returning the retained request.
        let mut changes = request.live().changes();
        let inner = Arc::downgrade(&self.inner);
        let task_request = request.clone();
        let task = self.inner.tasks.track_future(async move {
            loop {
                let Some(inner) = inner.upgrade() else {
                    return;
                };
                let publications = Publications { inner };
                let terminal = publications.consume_signing(id, author, &task_request);
                drop(publications);
                if terminal || changes.changed().await.is_err() {
                    return;
                }
            }
        });
        let task = runtime.spawn(task).abort_handle();
        self.inner
            .signing
            .lock()
            .expect("Publications signing lock poisoned")
            .insert(id, SigningWork { request, task });
    }

    fn consume_signing(
        &self,
        id: PublicationId,
        author: PublicKey,
        request: &SigningRequest,
    ) -> bool {
        let result = request.snapshot();
        let Some(result) = result.as_ref() else {
            // Waiting for the signer or signing. A request that closes with no
            // result ended with Accounts; a restart signs again.
            return false;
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
        if publication.stopped
            || publication.author != author
            || !has_zero_signature(&publication.event)
            || publication.progress != Progress::Signing
        {
            return true;
        }
        match result {
            Ok(event)
                if event.pubkey == publication.event.pubkey
                    && event.id == publication.event.id
                    && event.created_at == publication.event.created_at
                    && event.kind == publication.event.kind
                    && event.tags == publication.event.tags
                    && event.content == publication.event.content
                    && !has_zero_signature(event) =>
            {
                publication.event = event.clone();
                publication.progress = Progress::Accepting;
            }
            Ok(_) => {
                publication.progress = Progress::Failed(PublicationError::Signing(
                    "the signer returned a different event".into(),
                ));
            }
            Err(error) => {
                publication.progress =
                    Progress::Failed(PublicationError::Signing(error.to_string()));
            }
        }
        let (_, changed) = self.commit_progress(next, id);
        self.inner
            .signing
            .lock()
            .expect("Publications signing lock poisoned")
            .remove(&id);
        drop(_transition);
        self.notify_changed(changed);
        true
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
            let state = self.inner.state.lock().expect("Publications lock poisoned");
            match state.publications.get(&id) {
                Some(publication)
                    if publication.progress == Progress::Accepting && !publication.stopped =>
                {
                    (publication.event.clone(), self.inner.tasks.token())
                }
                _ => return,
            }
        };
        let acceptance = self
            .inner
            .events
            .accept([event.clone()], Source::Local)
            .into_iter()
            .next()
            .expect("one delivery has one result");
        let _transition = self
            .inner
            .transition
            .lock()
            .expect("Publications lock poisoned");
        if self.ensure_running().is_err() {
            return;
        }
        let refused = |message: &str| Progress::Failed(PublicationError::Event(message.into()));
        let progress = match acceptance {
            Ok(()) => Progress::Accepted,
            Err(AcceptError::BadId) => refused("the event id does not match its content"),
            Err(AcceptError::BadSignature) => refused("the event signature is invalid"),
            Err(AcceptError::Closed) => return,
            Err(AcceptError::Store(_)) => refused("the event store failed"),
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
        if publication.stopped
            || publication.progress != Progress::Accepting
            || publication.event != event
        {
            return;
        }
        publication.progress = progress;
        let (_, changed) = self.commit_progress(next, id);
        drop(_transition);
        self.notify_changed(changed);
        self.ensure_sends(id);
    }

    #[cfg(test)]
    fn condition(&self) -> Condition {
        self.inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone()
    }

    fn ensure_running(&self) -> Result<(), ProgressError> {
        match self
            .inner
            .condition
            .lock()
            .expect("Publications lock poisoned")
            .clone()
        {
            Condition::Running => Ok(()),
            Condition::Failed(error) => Err(ProgressError::Failed(error)),
            Condition::Closed => Err(ProgressError::Closed),
        }
    }

    fn commit_progress(
        &self,
        mut next: PublicationStoreState,
        publication: PublicationId,
    ) -> (Result<(), ProgressError>, bool) {
        next.revision += 1;
        match self.inner.store.commit(next.clone()) {
            StoreCommit::Committed => {
                let revision = next.revision;
                *self.inner.state.lock().expect("Publications lock poisoned") = next;
                self.publish_publication_revision_locked(publication, revision);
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
        if matches!(*condition, Condition::Running) {
            *condition = Condition::Failed(error);
            self.close_publication_signals_locked();
            let routes = std::mem::take(
                &mut *self
                    .inner
                    .routes
                    .lock()
                    .expect("Publications lock poisoned"),
            );
            let route_tasks = std::mem::take(
                &mut *self
                    .inner
                    .route_tasks
                    .lock()
                    .expect("Publications route-task lock poisoned"),
            );
            let signing = std::mem::take(
                &mut *self
                    .inner
                    .signing
                    .lock()
                    .expect("Publications signing lock poisoned"),
            );
            let sends = std::mem::take(
                &mut *self
                    .inner
                    .sends
                    .lock()
                    .expect("Publications send lock poisoned"),
            );
            drop(routes);
            for task in route_tasks.into_values() {
                task.abort();
            }
            for work in signing.into_values() {
                work.task.abort();
                drop(work.request);
            }
            for send in sends.into_values() {
                send.abort();
            }
            true
        } else {
            false
        }
    }

    fn publish_publication_revision_locked(&self, publication: PublicationId, revision: u64) {
        self.inner
            .publication_signals
            .lock()
            .expect("Publications signal lock poisoned")
            .entry(publication)
            .or_insert_with(|| watch::channel(revision).0)
            .send_replace(revision);
    }

    fn close_publication_signals_locked(&self) {
        self.inner
            .publication_signals
            .lock()
            .expect("Publications signal lock poisoned")
            .clear();
    }

    fn notify_changed(&self, changed: bool) {
        if changed {
            #[cfg(test)]
            self.pause_before_next_notification();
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

    #[cfg(test)]
    fn pause_before_next_notification(&self) {
        let pause = self
            .inner
            .notification_pause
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
    fn pause_before_next_notification_with(&self, pause: TransitionPause) {
        *self
            .inner
            .notification_pause
            .lock()
            .expect("Publications lock poisoned") = Some(pause);
    }
}

/// A retained identity; dropping it never changes durable publication state.
pub struct Publication<P: PublicationStore> {
    publications: Publications<P>,
    id: PublicationId,
    last_reported_revision: AtomicU64,
    receiver: watch::Receiver<u64>,
}

impl<P: PublicationStore> Clone for Publication<P> {
    fn clone(&self) -> Self {
        Self {
            publications: self.publications.clone(),
            id: self.id,
            last_reported_revision: AtomicU64::new(
                self.last_reported_revision.load(Ordering::Acquire),
            ),
            receiver: self.receiver.clone(),
        }
    }
}

impl<P: PublicationStore> Publication<P> {
    /// Returns this retained publication's durable identity.
    pub fn id(&self) -> PublicationId {
        self.id
    }
    /// Returns the current publication state, if it has not been removed.
    pub fn current(&self) -> Option<PublicationState> {
        self.publications.current().publication(self.id).cloned()
    }

    /// The exact retained implicit route, when routing has been installed.
    /// Explicit publications always return `None`.
    pub fn route(&self) -> Option<Route> {
        self.current()
            .filter(|state| state.routing())
            .and_then(|_| self.publications.route(self.id))
    }

    /// Durably stops this publication, then releases its signing, routing,
    /// and unanswered relay-send work. Retained event, destinations, and
    /// answers remain unchanged. Repeating a successful stop is idempotent.
    ///
    /// # Errors
    ///
    /// Returns the owner failure or closure, or reports that the retained
    /// publication identity is unknown.
    pub fn stop(&self) -> Result<(), ProgressError> {
        self.publications.stop(self.id)
    }

    /// Waits for this publication's next retained change. Each clone reports
    /// revisions independently. Returns `false` after the owner closes or
    /// fails once this handle has reported its final committed revision.
    pub async fn changed(&self) -> bool {
        let mut receiver = self.receiver.clone();
        loop {
            let revision = *receiver.borrow_and_update();
            let reported = self.last_reported_revision.load(Ordering::Acquire);
            if revision > reported
                && self
                    .last_reported_revision
                    .compare_exchange(reported, revision, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                return true;
            }
            if receiver.changed().await.is_err() {
                return false;
            }
        }
    }
}

/// Explains why a new publication could not be durably accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// Relay work is disabled, or no relay is set and routing is off; nothing was admitted.
    NoDeliveryPath {
        id: PublicationId,
    },
    Closed {
        id: PublicationId,
    },
    NoCurrentAccount {
        id: PublicationId,
    },
    /// The builder or all-zero Event author has no attached signing capability.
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
            Self::NoDeliveryPath { id } => write!(
                f,
                "publication {id} has no delivery path: relay work is disabled, or no relay is set and routing is off"
            ),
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
            Self::NoDeliveryPath { .. }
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
    NotRouted,
}

impl fmt::Display for ProgressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("publication owner is closed"),
            Self::Failed(error) => write!(f, "publication owner failed: {error}"),
            Self::UnknownPublication(id) => write!(f, "publication {id} is not retained"),
            Self::WrongDelivery => f.write_str("relay answer does not name this delivery"),
            Self::NotRouted => f.write_str("publication has no open routed destination set"),
        }
    }
}

impl std::error::Error for ProgressError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Failed(error) => Some(error),
            Self::Closed | Self::UnknownPublication(_) | Self::WrongDelivery | Self::NotRouted => {
                None
            }
        }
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
    routing: bool,
    stopped: bool,
    event: Event,
    progress: WireProgress,
    destinations: Vec<String>,
    answers: Vec<WireAnswer>,
}
#[derive(Serialize, Deserialize)]
enum WireProgress {
    Signing,
    Accepting,
    Accepted,
    SigningFailed(String),
    EventFailed(String),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireAnswer {
    relay: String,
    answer: WireSent,
}
#[derive(Serialize, Deserialize)]
enum WireSent {
    Accepted(String),
    Refused(String),
}

/// Backend support: serializes a complete owner level.
pub fn encode_store_state(state: &PublicationStoreState) -> Result<Vec<u8>, StoreFailure> {
    let publications = state
        .publications
        .values()
        .map(|publication| {
            let progress = match &publication.progress {
                Progress::Signing => WireProgress::Signing,
                Progress::Accepting => WireProgress::Accepting,
                Progress::Accepted => WireProgress::Accepted,
                Progress::Failed(PublicationError::Signing(message)) => {
                    WireProgress::SigningFailed(message.clone())
                }
                Progress::Failed(PublicationError::Event(message)) => {
                    WireProgress::EventFailed(message.clone())
                }
            };
            Ok(WirePublication {
                id: publication.id.to_string(),
                routing: publication.routing,
                stopped: publication.stopped,
                event: publication.event.clone(),
                progress,
                destinations: publication
                    .destinations
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                answers: publication
                    .answers
                    .iter()
                    .map(|(relay, answer)| WireAnswer {
                        relay: relay.to_string(),
                        answer: match answer {
                            Sent::Accepted { message } => WireSent::Accepted(message.clone()),
                            Sent::Refused { message } => WireSent::Refused(message.clone()),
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
        let event = publication.event;
        let author = event.pubkey;
        let progress = match publication.progress {
            WireProgress::Signing => Progress::Signing,
            WireProgress::Accepting => Progress::Accepting,
            WireProgress::Accepted => Progress::Accepted,
            WireProgress::SigningFailed(message) => {
                Progress::Failed(PublicationError::Signing(message))
            }
            WireProgress::EventFailed(message) => {
                Progress::Failed(PublicationError::Event(message))
            }
        };
        let destinations = publication
            .destinations
            .into_iter()
            .map(|destination| {
                RelayUrl::parse(&destination)
                    .map_err(|_| StoreFailure::new("invalid persisted destination relay"))
            })
            .collect::<Result<BTreeSet<_>, StoreFailure>>()?;
        if !publication.routing && destinations.is_empty() {
            return Err(StoreFailure::new(
                "persisted publication has no delivery path",
            ));
        }
        let answers = publication
            .answers
            .into_iter()
            .map(|answer| {
                let relay = RelayUrl::parse(&answer.relay)
                    .map_err(|_| StoreFailure::new("invalid persisted answer relay"))?;
                Ok((
                    relay,
                    match answer.answer {
                        WireSent::Accepted(message) => Sent::Accepted { message },
                        WireSent::Refused(message) => Sent::Refused { message },
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, StoreFailure>>()?;
        publications.insert(
            id,
            PublicationState {
                id,
                author,
                routing: publication.routing,
                stopped: publication.stopped,
                event,
                progress,
                destinations,
                answers,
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
    use fava_event_model::{Retention, VerifiedEvent};
    use fava_event_store::{EventStore, EventStoreError};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events::Events;
    use fava_live::Changes;
    use fava_live::Value;
    use fava_routing::{Destination, RouteRequest, Router, RouterWork, Routers};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{
        EventBuilder, Filter, FinalizeEvent, Keys, Kind, SignEvent, Timestamp, UnsignedEvent,
    };

    use super::*;

    static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

    fn relay(value: &str) -> RelayUrl {
        RelayUrl::parse(value).unwrap()
    }

    fn fixed(relays: impl IntoIterator<Item = RelayUrl>) -> PublishOptions {
        PublishOptions {
            on_relays: relays.into_iter().collect(),
            routing: false,
            ..PublishOptions::default()
        }
    }

    #[derive(Clone, Default)]
    struct RecordingStore {
        memory: MemoryPublicationStore,
        commits: Arc<AtomicUsize>,
    }

    impl PublicationStore for RecordingStore {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.memory.read()
        }

        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            self.commits.fetch_add(1, Ordering::SeqCst);
            self.memory.commit(next)
        }
    }

    fn event_store() -> SqliteEventStore {
        let path = std::env::temp_dir().join(format!(
            "fava-publications-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        SqliteEventStore::create(path, Default::default()).unwrap()
    }

    fn event_owner() -> Events {
        Events::new(event_store())
    }
    fn signed(keys: &Keys, content: &str) -> Event {
        EventBuilder::new(Kind::TextNote, content)
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(keys)
            .unwrap()
    }
    fn owner(store: MemoryPublicationStore) -> Publications<MemoryPublicationStore> {
        let events = event_owner();
        Publications::new(store, Accounts::new(), events).unwrap()
    }

    fn assert_admitted(snapshot: &PublicationsSnapshot, id: PublicationId, event: &Event) {
        let publication = snapshot
            .publication(id)
            .expect("admitted publication missing");
        assert_eq!(publication.id(), id);
        assert_eq!(publication.event(), event);
    }

    fn assert_accepted_delivery(
        snapshot: &PublicationsSnapshot,
        id: PublicationId,
        relay: &RelayUrl,
        event: &Event,
    ) {
        let answer = snapshot
            .publication(id)
            .expect("delivered publication missing")
            .answer(relay)
            .expect("exact relay answer missing");
        assert_eq!(snapshot.publication(id).unwrap().event().id, event.id);
        assert_eq!(
            *answer,
            Sent::Accepted {
                message: String::new()
            }
        );
    }

    #[derive(Clone)]
    struct DelayedAcceptanceStore {
        inner: SqliteEventStore,
        delay_next: Arc<AtomicBool>,
        entered: mpsc::Sender<()>,
        release: Arc<Mutex<mpsc::Receiver<()>>>,
    }

    impl EventStore for DelayedAcceptanceStore {
        fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
            self.inner.has_event_id(id)
        }

        fn save(
            &self,
            events: &[VerifiedEvent],
            source: &Source,
        ) -> Result<Vec<Retention>, EventStoreError> {
            if self.delay_next.swap(false, Ordering::SeqCst) {
                self.entered.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            }
            self.inner.save(events, source)
        }

        fn query(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<Vec<EventRecord>, EventStoreError> {
            self.inner.query(filters, sources)
        }

        fn count(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<u64, EventStoreError> {
            self.inner.count(filters, sources)
        }
    }

    fn event_target(event: Event, relay: Option<RelayUrl>) -> EventTarget {
        let events = event_owner();
        let id = event.id;
        events
            .accept([event], relay.map_or(Source::Local, Source::Relay))
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        let record = events
            .watch(vec![Filter::new().id(id)])
            .unwrap()
            .1
            .into_iter()
            .find(|record| record.event().id == id)
            .unwrap();
        EventTarget::from_record(&record)
    }

    fn repost_target(event: Event, relay: Option<RelayUrl>) -> RepostTarget {
        event_target(event, relay).try_into().unwrap()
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
        let target = event_target(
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
        let target = event_target(event, None);
        assert_eq!(
            repost(&target.clone().try_into().unwrap()),
            Err(ConstructionError::MissingRelayHint)
        );

        let relay = relay("wss://explicit-hint.example");
        let repost = repost(
            &target
                .clone()
                .with_relay_hint(relay.clone())
                .try_into()
                .unwrap(),
        )
        .unwrap();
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
    fn ordinary_targets_accept_local_placeholders_but_repost_targets_verify() {
        let valid = signed(&Keys::generate(), "target");
        let zero = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags.clone(),
            valid.content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        let zero_target =
            EventTarget::from_record(&EventRecord::new(Arc::new(zero.clone()), [Source::Local]));
        assert!(reply(&zero_target).is_ok());
        assert!(matches!(
            RepostTarget::try_from(zero_target),
            Err(VerifyEventError::BadSignature)
        ));

        let invalid = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags,
            "changed",
            valid.sig,
        );
        let invalid_target =
            EventTarget::from_record(&EventRecord::new(Arc::new(invalid), [Source::Local]));
        assert!(matches!(
            RepostTarget::try_from(invalid_target),
            Err(VerifyEventError::BadId)
        ));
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
        let target = event_target(parent.clone(), Some(relay.clone()));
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
        let builder = reply(&event_target(comment.clone(), Some(relay.clone()))).unwrap();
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
        let builder = reply(&event_target(target.clone(), Some(relay.clone()))).unwrap();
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
        let publications =
            Publications::new(store.clone(), accounts.clone(), event_owner()).unwrap();
        let builder = EventBuilder::new(Kind::TextNote, "durable tagged builder")
            .tag_value(Tag::parse(["unknown", "raw"]).unwrap())
            .unwrap()
            .tag_value(mentioned.public_key())
            .unwrap();
        let publication = publications
            .publish(builder.clone(), PublishOptions::default())
            .unwrap();
        drop(publication);
        drop(publications);

        let reopened = Publications::new(store, accounts, event_owner()).unwrap();
        let snapshot = reopened.current();
        let persisted = snapshot.publications().next().unwrap();
        assert_eq!(persisted.event().kind, builder.kind);
        assert_eq!(persisted.event().tags, builder.tags);
        assert_eq!(persisted.event().content, builder.content);
        assert!(has_zero_signature(persisted.event()));
    }

    #[test]
    fn repost_uses_pinned_kind_body_references_and_protected_content() {
        let keys = Keys::generate();
        let relay = relay("wss://repost.example");
        let note = EventBuilder::new(Kind::TextNote, "note")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let note_target = repost_target(note.clone(), Some(relay.clone()));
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
        let generic = repost(&repost_target(address.clone(), Some(relay.clone()))).unwrap();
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
            repost(&repost_target(protected, Some(relay)))
                .unwrap()
                .content
                .is_empty()
        );
    }

    #[derive(Clone)]
    struct TestRoute {
        value: Value<Vec<RelayUrl>>,
    }

    impl TestRoute {
        fn new(destinations: impl IntoIterator<Item = RelayUrl>) -> Self {
            Self {
                value: Value::new(destinations.into_iter().collect()),
            }
        }

        fn set(&self, destinations: impl IntoIterator<Item = RelayUrl>) {
            self.value.set(destinations.into_iter().collect()).unwrap();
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
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            Box::new(self.0.clone())
        }
    }

    impl RouterWork for TestRoute {
        fn routes(&self, _: &[Destination]) -> Vec<Destination> {
            self.value
                .snapshot()
                .iter()
                .map(|relay| Destination {
                    relay: relay.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                })
                .collect()
        }

        fn changes(&self) -> Option<Changes> {
            Some(self.value.live().changes())
        }
    }

    #[derive(Clone)]
    struct CountingRouter {
        value: Value<Vec<RelayUrl>>,
        active: Arc<AtomicUsize>,
    }

    struct CountingRouteWork {
        value: Value<Vec<RelayUrl>>,
        active: Arc<AtomicUsize>,
    }

    impl Drop for CountingRouteWork {
        fn drop(&mut self) {
            self.active.fetch_sub(1, Ordering::SeqCst);
        }
    }

    impl Router for CountingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            self.active.fetch_add(1, Ordering::SeqCst);
            Box::new(CountingRouteWork {
                value: self.value.clone(),
                active: Arc::clone(&self.active),
            })
        }
    }

    impl RouterWork for CountingRouteWork {
        fn routes(&self, _: &[Destination]) -> Vec<Destination> {
            self.value
                .snapshot()
                .iter()
                .map(|relay| Destination {
                    relay: relay.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                })
                .collect()
        }

        fn changes(&self) -> Option<Changes> {
            Some(self.value.live().changes())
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
        let events = event_owner();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, events).unwrap();
        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "offline routed").tag(
                    nostr::prelude::Tag::parse(["p", recipient.public_key().to_hex().as_str()])
                        .unwrap(),
                ),
                PublishOptions::default(),
            )
            .unwrap();
        let state = publication.current().unwrap();
        assert_eq!(state.progress, Progress::Signing);
        let description = state
            .routed_description()
            .expect("routed unsigned publication retains its route facts");
        assert_eq!(description.author(), author.public_key());
        assert_eq!(description.kind(), Kind::TextNote);
        assert_eq!(description.content(), "offline routed");
        assert_eq!(description.tags(), &state.event().tags);

        let explicit = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "explicit"),
                fixed([relay("wss://explicit.example")]),
            )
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

    async fn assert_no_delivery_path_has_no_effect(
        publications: &Publications<RecordingStore>,
        store: &RecordingStore,
        events: &Events,
        signer_calls: &AtomicUsize,
        input: EventInput,
        options: PublishOptions,
    ) {
        let before = publications.current();
        let persisted_before = store.read().unwrap().snapshot();
        let changes = publications.subscribe_changes();
        let condition_before = publications.condition();
        let commits_before = store.commits.load(Ordering::SeqCst);
        let sign_calls_before = signer_calls.load(Ordering::SeqCst);
        let accepted_before = events
            .count(&[Filter::new().kind(Kind::TextNote)], None)
            .unwrap();
        let routes_before = publications
            .inner
            .routes
            .lock()
            .expect("Publications routes lock poisoned")
            .len();

        let error = match publications.publish(input, options) {
            Ok(_) => panic!("path-less publication was admitted"),
            Err(error) => error,
        };
        let PublishError::NoDeliveryPath { id } = error else {
            panic!("expected NoDeliveryPath, got {error:?}")
        };

        let after = publications.current();
        assert!(after.publication(id).is_none());
        assert_eq!(after.revision(), before.revision());
        assert_eq!(after.publications().count(), before.publications().count());
        assert_eq!(after, before);
        assert_eq!(store.read().unwrap().snapshot(), persisted_before);
        assert_eq!(store.commits.load(Ordering::SeqCst), commits_before);
        assert_eq!(signer_calls.load(Ordering::SeqCst), sign_calls_before);
        assert_eq!(
            events
                .count(&[Filter::new().kind(Kind::TextNote)], None)
                .unwrap(),
            accepted_before
        );
        assert_eq!(publications.condition(), condition_before);
        assert_eq!(
            publications
                .inner
                .routes
                .lock()
                .expect("Publications routes lock poisoned")
                .len(),
            routes_before
        );
        assert!(!changes.has_changed().unwrap());
    }

    fn available_accounts(calls: &Arc<AtomicUsize>) -> (Accounts, Keys) {
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(CountingSigner {
                keys: keys.clone(),
                calls: Arc::clone(calls),
            }))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        (accounts, keys)
    }

    #[tokio::test]
    async fn publish_refuses_every_missing_delivery_path_before_any_other_effect() {
        let store = RecordingStore::default();
        let signer_calls = Arc::new(AtomicUsize::new(0));
        let (accounts, keys) = available_accounts(&signer_calls);
        let events = event_owner();
        let publications = Publications::new(store.clone(), accounts, events.clone()).unwrap();
        publications.install_routing(TestRoute::new([relay("wss://routed.example")]).routing());
        let disabled = PublishOptions {
            relay_work: false,
            on_relays: BTreeSet::from([relay("wss://explicit.example")]),
            routing: true,
            ..PublishOptions::default()
        };
        let empty_unrouted = PublishOptions {
            routing: false,
            ..PublishOptions::default()
        };

        for options in [disabled, empty_unrouted] {
            assert_no_delivery_path_has_no_effect(
                &publications,
                &store,
                &events,
                &signer_calls,
                EventInput::Event(signed(&keys, "signed refusal")),
                options.clone(),
            )
            .await;
            assert_no_delivery_path_has_no_effect(
                &publications,
                &store,
                &events,
                &signer_calls,
                EventInput::Builder(EventBuilder::new(Kind::TextNote, "unsigned refusal")),
                options,
            )
            .await;
        }
        assert_eq!(signer_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn no_delivery_path_precedes_account_signer_closed_and_failed_errors() {
        let no_path = PublishOptions {
            routing: false,
            ..PublishOptions::default()
        };

        let store = RecordingStore::default();
        let events = event_owner();
        let no_account_calls = Arc::new(AtomicUsize::new(0));
        let publications =
            Publications::new(store.clone(), Accounts::new(), events.clone()).unwrap();
        assert_no_delivery_path_has_no_effect(
            &publications,
            &store,
            &events,
            &no_account_calls,
            EventInput::Builder(EventBuilder::new(Kind::TextNote, "no account")),
            no_path.clone(),
        )
        .await;

        let store = RecordingStore::default();
        let events = event_owner();
        let account_without_signer = Keys::generate();
        let accounts = Accounts::new();
        accounts
            .add_account(account_without_signer.public_key())
            .unwrap();
        accounts
            .select_account(account_without_signer.public_key())
            .unwrap();
        let no_signer_calls = Arc::new(AtomicUsize::new(0));
        let publications = Publications::new(store.clone(), accounts, events.clone()).unwrap();
        assert_no_delivery_path_has_no_effect(
            &publications,
            &store,
            &events,
            &no_signer_calls,
            EventInput::Builder(EventBuilder::new(Kind::TextNote, "no signer")),
            no_path.clone(),
        )
        .await;

        let store = RecordingStore::default();
        let events = event_owner();
        let closed_calls = Arc::new(AtomicUsize::new(0));
        let (accounts, _) = available_accounts(&closed_calls);
        let publications = Publications::new(store.clone(), accounts, events.clone()).unwrap();
        publications.shutdown().await;
        assert_no_delivery_path_has_no_effect(
            &publications,
            &store,
            &events,
            &closed_calls,
            EventInput::Builder(EventBuilder::new(Kind::TextNote, "closed")),
            no_path.clone(),
        )
        .await;

        let store = RecordingStore::default();
        let events = event_owner();
        let failed_calls = Arc::new(AtomicUsize::new(0));
        let (accounts, failed_keys) = available_accounts(&failed_calls);
        let publications = Publications::new(store.clone(), accounts, events.clone()).unwrap();
        store
            .memory
            .push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
                "uncertain fsync",
            )));
        assert!(matches!(
            publications.publish(
                signed(&failed_keys, "fail owner"),
                PublishOptions::default()
            ),
            Err(PublishError::Indeterminate { .. })
        ));
        assert!(matches!(publications.condition(), Condition::Failed(_)));
        assert_no_delivery_path_has_no_effect(
            &publications,
            &store,
            &events,
            &failed_calls,
            EventInput::Builder(EventBuilder::new(Kind::TextNote, "failed")),
            no_path,
        )
        .await;
    }

    #[test]
    fn routed_empty_publication_is_admitted() {
        let publications = owner(MemoryPublicationStore::new());
        let publication = publications
            .publish(
                signed(&Keys::generate(), "routed empty"),
                PublishOptions::default(),
            )
            .unwrap();
        let state = publication.current().unwrap();
        assert!(state.routing());
        assert!(state.destinations().next().is_none());
        assert_eq!(state.event().content, "routed empty");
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

    async fn wait_for_state(
        publication: &Publication<MemoryPublicationStore>,
        matches: impl Fn(&PublicationState) -> bool,
    ) {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if publication.current().is_some_and(|state| matches(&state)) {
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
        let publications = Publications::new(store, accounts, event_owner()).unwrap();
        let keys = Keys::generate();
        let event = signed(&keys, "externally signed");
        let publication = publications
            .publish(event.clone(), fixed([relay("wss://one.example")]))
            .unwrap();

        publications.advance_signing();
        assert_eq!(publication.current().unwrap().progress, Progress::Accepting);
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        assert_eq!(state.author(), keys.public_key());
        assert_eq!(state.event(), &event);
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
    fn every_admitted_input_exposes_one_mandatory_event() {
        let accounts = Accounts::new();
        let author = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner {
                keys: author.clone(),
            }))
            .unwrap();
        accounts.select_account(author.public_key()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, event_owner()).unwrap();
        let relay = relay("wss://one.example");

        let builder = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "builder"),
                fixed([relay.clone()]),
            )
            .unwrap();
        assert!(has_zero_signature(builder.current().unwrap().event()));

        let valid = signed(&Keys::generate(), "valid event");
        let valid_publication = publications
            .publish(valid.clone(), fixed([relay.clone()]))
            .unwrap();
        assert_eq!(valid_publication.current().unwrap().event(), &valid);

        let invalid = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags.clone(),
            "invalid body",
            valid.sig,
        );
        let invalid_publication = publications
            .publish(invalid.clone(), fixed([relay.clone()]))
            .unwrap();
        assert_eq!(invalid_publication.current().unwrap().event(), &invalid);

        let zero = Event::new(
            builder.current().unwrap().event().id,
            author.public_key(),
            builder.current().unwrap().event().created_at,
            Kind::TextNote,
            builder.current().unwrap().event().tags.clone(),
            builder.current().unwrap().event().content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        let zero_publication = publications.publish(zero.clone(), fixed([relay])).unwrap();
        assert_eq!(zero_publication.current().unwrap().event(), &zero);
    }

    #[tokio::test]
    async fn invalid_nonzero_signature_fails_acceptance_without_changing_the_retained_event() {
        let valid = signed(&Keys::generate(), "valid");
        let wrong_signature = signed(&Keys::generate(), "wrong signer").sig;
        let invalid = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags,
            valid.content,
            wrong_signature,
        );
        assert!(invalid.verify_id());
        assert!(!invalid.verify_signature());
        let publications = owner(MemoryPublicationStore::new());
        let publication = publications
            .publish(invalid.clone(), fixed([relay("wss://one.example")]))
            .unwrap();

        publications.advance_event_acceptance();
        wait_for_state(&publication, |state| {
            matches!(state.error(), Some(PublicationError::Event(_)))
        })
        .await;
        assert_eq!(publication.current().unwrap().event(), &invalid);
        assert!(publications.current().test_pending_sends().is_empty());
    }

    #[tokio::test]
    async fn signer_result_with_a_different_retained_id_is_refused() {
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner { keys: keys.clone() }))
            .unwrap();
        let canonical = signed(&keys, "body");
        let different_id = signed(&Keys::generate(), "different id").id;
        let malformed = Event::new(
            different_id,
            canonical.pubkey,
            canonical.created_at,
            canonical.kind,
            canonical.tags,
            canonical.content,
            Signature::from_byte_array([0; 64]),
        );
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            event_owner(),
        )
        .unwrap();
        let publication = publications
            .publish(malformed.clone(), fixed([relay("wss://one.example")]))
            .unwrap();
        accounts
            .replace_signer(Arc::new(LocalSigner::new(keys)))
            .unwrap();
        publications.advance_signing();
        wait_for_state(&publication, |state| {
            matches!(state.error(), Some(PublicationError::Signing(_)))
        })
        .await;
        assert_eq!(publication.current().unwrap().event(), &malformed);
        assert!(has_zero_signature(publication.current().unwrap().event()));
    }

    #[test]
    fn aborted_acceptance_has_an_attempted_id_but_no_visible_fact() {
        let store = MemoryPublicationStore::new();
        store.push_outcome(StoreCommit::Aborted);
        let publications = owner(store);
        let error = match publications
            .publish(signed(&Keys::generate(), "no"), PublishOptions::default())
        {
            Err(error) => error,
            Ok(_) => panic!("acceptance unexpectedly committed"),
        };
        let PublishError::Aborted { id } = error else {
            panic!("expected aborted")
        };
        assert!(publications.current().publication(id).is_none());
        assert!(matches!(publications.condition(), Condition::Running));
    }

    #[test]
    fn indeterminate_acceptance_fails_the_owner_without_exposing_the_attempt() {
        let store = MemoryPublicationStore::new();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "uncertain fsync",
        )));
        let publications = owner(store);
        let error = match publications
            .publish(signed(&Keys::generate(), "no"), PublishOptions::default())
        {
            Err(error) => error,
            Ok(_) => panic!("acceptance unexpectedly committed"),
        };
        let PublishError::Indeterminate { id, .. } = error else {
            panic!("expected indeterminate")
        };
        assert!(publications.current().publication(id).is_none());
        assert!(matches!(publications.condition(), Condition::Failed(_)));
    }

    #[test]
    fn admission_commit_pause_serializes_two_admissions_before_installing_current_state() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let first_event = signed(&Keys::generate(), "first paused admission");
        let second_event = signed(&Keys::generate(), "second competing admission");
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        publications.pause_after_next_successful_admission_commit(TransitionPause {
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
                        .publish(first_event_for_call, PublishOptions::default())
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
                        .publish(second_event_for_call, PublishOptions::default())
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
            .publish(delivered_event.clone(), fixed([relay.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        let admission_event = signed(&Keys::generate(), "paused admission alongside delivery");
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        publications.pause_after_next_successful_admission_commit(TransitionPause {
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
                        .publish(admission_event_for_call, PublishOptions::default())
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
                .send(progressing.inject_answer_for_test(
                    delivery_id,
                    delivery_relay,
                    delivered_event_for_call.id,
                    Sent::Accepted {
                        message: String::new(),
                    },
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
    fn post_acceptance_failure_retains_the_event_and_withdraws_demand() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let event = signed(&Keys::generate(), "overlap");
        let publication = publications
            .publish(event.clone(), fixed([relay("wss://one.example")]))
            .unwrap();
        store.push_outcome(StoreCommit::Aborted);

        publications.advance_event_acceptance();

        assert!(matches!(publications.condition(), Condition::Failed(_)));
        let state = publication.current().unwrap();
        assert_eq!(state.event(), &event);
        assert!(publications.current().test_pending_sends().is_empty());
        assert!(!state.is_terminal());
    }

    #[test]
    fn indeterminate_after_events_acceptance_retains_the_same_event() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let event = signed(&Keys::generate(), "overlap");
        let publication = publications
            .publish(event.clone(), fixed([relay("wss://one.example")]))
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new("lost ack")));

        publications.advance_event_acceptance();

        assert!(matches!(
            publication.publications.condition(),
            Condition::Failed(_)
        ));
        let state = publication.current().unwrap();
        assert_eq!(state.event(), &event);
        assert!(publications.current().test_pending_sends().is_empty());
        assert!(!state.is_terminal());
    }

    #[test]
    fn obsolete_events_result_does_not_advance_a_failed_publication_owner() {
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let event_store = DelayedAcceptanceStore {
            inner: event_store(),
            delay_next: Arc::new(AtomicBool::new(true)),
            entered,
            release: Arc::new(Mutex::new(released)),
        };
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            Accounts::new(),
            Events::new(event_store),
        )
        .unwrap();
        let publication = publications
            .publish(
                signed(&Keys::generate(), "stale Events result"),
                PublishOptions::default(),
            )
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
            publication.publications.condition(),
            Condition::Failed(_)
        ));
        assert_eq!(publication.current().unwrap().progress, Progress::Accepting);
    }

    #[test]
    fn failed_owner_rejects_new_acceptance() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let publication = publications
            .publish(
                signed(&Keys::generate(), "first"),
                PublishOptions::default(),
            )
            .unwrap();
        store.push_outcome(StoreCommit::Aborted);
        publications.advance_event_acceptance();

        assert!(matches!(
            publications.publish(
                signed(&Keys::generate(), "second"),
                PublishOptions::default()
            ),
            Err(PublishError::Failed { .. })
        ));
        assert!(matches!(
            publication.publications.condition(),
            Condition::Failed(_)
        ));
    }

    #[tokio::test]
    async fn failed_owner_closes_a_publication_wait_with_no_pending_change() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let publication = publications
            .publish(signed(&Keys::generate(), "wake"), PublishOptions::default())
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new("lost ack")));

        let waiting = publication.clone();
        let wait = tokio::spawn(async move { waiting.changed().await });
        tokio::task::yield_now().await;
        publications.advance_event_acceptance();
        assert!(
            !tokio::time::timeout(std::time::Duration::from_secs(1), wait)
                .await
                .expect("publication wait did not close")
                .expect("publication waiter panicked")
        );
        assert!(matches!(
            publication.publications.condition(),
            Condition::Failed(_)
        ));
        assert!(!publication.changed().await);
    }

    #[tokio::test]
    async fn publication_changes_are_isolated_and_each_clone_reports_them() {
        let publications = owner(MemoryPublicationStore::new());
        let relay_a = relay("wss://a.example");
        let relay_b = relay("wss://b.example");
        let event_a = signed(&Keys::generate(), "a");
        let event_b = signed(&Keys::generate(), "b");
        let publication_a = publications
            .publish(event_a.clone(), fixed([relay_a.clone()]))
            .unwrap();
        let publication_b = publications
            .publish(event_b.clone(), fixed([relay_b.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        let observer_a = publications.publication(publication_a.id());
        let clone_a = observer_a.clone();
        let waiting_a = observer_a.clone();
        let wait = tokio::spawn(async move { waiting_a.changed().await });
        tokio::task::yield_now().await;

        publications
            .inject_answer_for_test(
                publication_b.id(),
                relay_b,
                event_b.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert!(!wait.is_finished(), "a sibling publication woke the waiter");

        publications
            .inject_answer_for_test(
                publication_a.id(),
                relay_a,
                event_a.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(1), wait)
                .await
                .expect("publication A did not wake")
                .expect("publication A waiter panicked")
        );
        assert!(clone_a.changed().await);
    }

    #[tokio::test]
    async fn committed_change_precedes_later_owner_failure_then_wait_closes() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store.clone());
        let relay_a = relay("wss://a.example");
        let relay_b = relay("wss://b.example");
        let event_a = signed(&Keys::generate(), "committed answer");
        let event_b = signed(&Keys::generate(), "failed answer");
        let publication_a = publications
            .publish(event_a.clone(), fixed([relay_a.clone()]))
            .unwrap();
        let publication_b = publications
            .publish(event_b.clone(), fixed([relay_b.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        let observer = publications.publication(publication_a.id());

        publications
            .inject_answer_for_test(
                publication_a.id(),
                relay_a.clone(),
                event_a.id,
                Sent::Accepted {
                    message: "committed".into(),
                },
            )
            .unwrap();
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "later failure",
        )));
        assert!(matches!(
            publications.inject_answer_for_test(
                publication_b.id(),
                relay_b,
                event_b.id,
                Sent::Accepted {
                    message: String::new(),
                }
            ),
            Err(ProgressError::Failed(_))
        ));

        assert!(observer.changed().await);
        assert!(matches!(
            observer.current().unwrap().answer(&relay_a),
            Some(Sent::Accepted { message }) if message == "committed"
        ));
        assert!(!observer.changed().await);
        assert!(matches!(observer.stop(), Err(ProgressError::Failed(_))));
    }

    #[tokio::test]
    async fn committed_revision_is_published_before_owner_failure_can_close_waiters() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store);
        let relay = relay("wss://committed-before-failure.example");
        let event = signed(&Keys::generate(), "committed before owner failure");
        let publication = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        let observer = publications.publication(publication.id());
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        publications.pause_before_next_notification_with(TransitionPause {
            entered,
            release: Mutex::new(released),
        });

        let progressing = publications.clone();
        let publication_id = publication.id();
        let relay_for_answer = relay.clone();
        let event_id = event.id;
        let answer = std::thread::spawn(move || {
            progressing.inject_answer_for_test(
                publication_id,
                relay_for_answer,
                event_id,
                Sent::Accepted {
                    message: "committed".into(),
                },
            )
        });
        let serialization_held = observed_entry.recv().unwrap();
        assert!(
            !serialization_held,
            "broad notification ran while the transition lock was held"
        );
        assert!(matches!(
            observer.current().unwrap().answer(&relay),
            Some(Sent::Accepted { message }) if message == "committed"
        ));

        publications.fail(StoreFailure::new("failure after committed state"));
        release.send(()).unwrap();
        answer.join().unwrap().unwrap();

        assert!(observer.changed().await);
        assert!(matches!(
            observer.current().unwrap().answer(&relay),
            Some(Sent::Accepted { message }) if message == "committed"
        ));
        assert!(!observer.changed().await);
    }

    #[tokio::test]
    async fn shutdown_wakes_a_publication_waiter_with_false() {
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner { keys: keys.clone() }))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, event_owner()).unwrap();
        let id = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "shutdown"),
                fixed([relay("wss://one.example")]),
            )
            .unwrap()
            .id();
        let publication = publications.publication(id);
        let waiting = publication.clone();
        let wait = tokio::spawn(async move { waiting.changed().await });
        tokio::task::yield_now().await;
        publications.shutdown().await;
        assert!(
            !tokio::time::timeout(std::time::Duration::from_secs(1), wait)
                .await
                .expect("publication wait did not close")
                .expect("publication waiter panicked")
        );
        assert_eq!(publication.stop(), Err(ProgressError::Closed));
        assert!(!publications.publication(id).changed().await);
    }

    #[test]
    fn explicit_terminality_uses_only_the_fixed_exact_delivery_set() {
        let store = MemoryPublicationStore::new();
        let publications = owner(store);
        let event = signed(&Keys::generate(), "deliver");
        let r1 = relay("wss://one.example");
        let r2 = relay("wss://two.example");
        let publication = publications
            .publish(
                event.clone(),
                fixed(BTreeSet::from([r1.clone(), r2.clone()])),
            )
            .unwrap();
        publications.advance_event_acceptance();
        assert!(!publication.current().unwrap().is_terminal());
        assert_eq!(publication.current().unwrap().event(), &event);
        publications
            .inject_answer_for_test(
                publication.id(),
                r1.clone(),
                event.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();
        assert!(!publication.current().unwrap().is_terminal());
        assert_eq!(publication.current().unwrap().event(), &event);
        publications
            .inject_answer_for_test(
                publication.id(),
                r2.clone(),
                event.id,
                Sent::Refused {
                    message: String::new(),
                },
            )
            .unwrap();
        let state = publication.current().unwrap();
        assert!(state.is_terminal());
        assert!(!state.all_destinations_accepted());
        assert_eq!(state.event(), &event);
        assert_eq!(
            publications.inject_answer_for_test(
                publication.id(),
                relay("wss://wrong.example"),
                event.id,
                Sent::Accepted {
                    message: String::new(),
                }
            ),
            Err(ProgressError::WrongDelivery)
        );
    }

    #[test]
    fn a_settled_delivery_keeps_the_relays_first_answer() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "answered twice");
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        let first = Sent::Accepted {
            message: String::new(),
        };
        publications
            .inject_answer_for_test(publication.id(), relay.clone(), event.id, first.clone())
            .unwrap();
        let revision = publications.current().revision();
        publications
            .inject_answer_for_test(
                publication.id(),
                relay.clone(),
                event.id,
                Sent::Refused {
                    message: "duplicate: already have this event".into(),
                },
            )
            .unwrap();

        let state = publication.current().unwrap();
        assert_eq!(state.answer(&relay), Some(&first));
        assert_eq!(publications.current().revision(), revision);
    }

    #[tokio::test]
    async fn a_settled_delivery_is_not_sent_again() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "already answered");
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        publications
            .inject_answer_for_test(
                publication.id(),
                relay.clone(),
                event.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();
        let (transport, mut control) = fava_relay::channel_transport::ChannelTransport::new();
        let events = event_owner();
        let pool = RelayPool::new(move |url| {
            fava_relay::Relay::new(url, transport.clone(), events.clone())
        });

        // A caller that read the delivery as Waiting before the answer was
        // recorded, and reaches the send after its task has finished.
        publications.start_send(publication.id(), relay, event, pool.clone());

        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(100),
                control.connects.recv()
            )
            .await
            .is_err(),
            "a settled delivery was sent again"
        );
        pool.shutdown().await;
    }

    #[test]
    fn explicit_relay_silence_stays_waiting_and_nonterminal() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "silent");
        let publication = publications
            .publish(
                event,
                fixed([relay("wss://one.example"), relay("wss://two.example")]),
            )
            .unwrap();
        publications.advance_event_acceptance();

        let state = publication.current().unwrap();
        assert_eq!(state.destinations().count(), 2);
        assert!(state.answers().next().is_none());
        assert!(!state.is_terminal());
        assert!(!state.all_destinations_accepted());
    }

    #[tokio::test]
    async fn stop_retains_event_destinations_and_answers_and_survives_restart() {
        let store = MemoryPublicationStore::new();
        let events = event_owner();
        let publications =
            Publications::new(store.clone(), Accounts::new(), events.clone()).unwrap();
        let event = signed(&Keys::generate(), "stopped publication");
        let one = relay("wss://one.example");
        let two = relay("wss://two.example");
        let three = relay("wss://three.example");
        let publication = publications
            .publish(
                event.clone(),
                fixed([one.clone(), two.clone(), three.clone()]),
            )
            .unwrap();
        publications.advance_event_acceptance();
        publications
            .inject_answer_for_test(
                publication.id(),
                one.clone(),
                event.id,
                Sent::Accepted {
                    message: "stored".into(),
                },
            )
            .unwrap();
        let before = publication.current().unwrap();
        assert!(!before.is_terminal());
        let observer = publications.publication(publication.id());

        publication.stop().unwrap();
        assert!(observer.changed().await);
        let stopped = publication.current().unwrap();
        assert!(stopped.stopped);
        assert!(stopped.is_terminal());
        assert!(!stopped.all_destinations_accepted());
        assert_eq!(stopped.event(), &event);
        assert_eq!(stopped.destinations, before.destinations);
        assert_eq!(stopped.answers, before.answers);
        assert_eq!(
            events
                .query(&[Filter::new().id(event.id)], None)
                .unwrap()
                .len(),
            1
        );
        assert!(publications.current().test_pending_sends().is_empty());

        publications
            .inject_answer_for_test(
                publication.id(),
                two,
                event.id,
                Sent::Refused {
                    message: "late".into(),
                },
            )
            .unwrap();
        assert_eq!(publication.current().unwrap(), stopped);
        let revision = publications.current().revision();
        publication.stop().unwrap();
        assert_eq!(publications.current().revision(), revision);

        let id = publication.id();
        drop(observer);
        drop(publication);
        drop(publications);
        let reopened = Publications::new(store, Accounts::new(), events).unwrap();
        let recovered = reopened.publication(id);
        let recovered_state = recovered.current().unwrap();
        assert!(recovered_state.stopped);
        assert!(recovered_state.is_terminal());
        assert_eq!(recovered_state.destinations, stopped.destinations);
        assert_eq!(recovered_state.answers, stopped.answers);
        assert!(reopened.current().test_pending_sends().is_empty());
        let recovered_revision = reopened.current().revision();
        recovered.stop().unwrap();
        assert_eq!(reopened.current().revision(), recovered_revision);
    }

    #[tokio::test]
    async fn stop_before_signing_retains_the_same_placeholder_event() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner { keys: keys.clone() }))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let events = event_owner();
        let publications = Publications::new(store.clone(), accounts, events.clone()).unwrap();
        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "stop before signing"),
                fixed([relay("wss://one.example")]),
            )
            .unwrap();
        let retained = publication.current().unwrap().event().clone();
        assert!(has_zero_signature(&retained));

        publication.stop().unwrap();
        publications.advance_signing();
        let stopped = publication.current().unwrap();
        assert!(stopped.stopped);
        assert!(stopped.is_terminal());
        assert_eq!(stopped.progress, Progress::Signing);
        assert_eq!(stopped.event(), &retained);
        assert!(
            publications
                .inner
                .signing
                .lock()
                .expect("Publications signing lock poisoned")
                .is_empty()
        );

        let id = publication.id();
        drop(publication);
        drop(publications);
        let online = Accounts::new();
        online
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        online.select_account(keys.public_key()).unwrap();
        let reopened = Publications::new(store, online, events).unwrap();
        reopened.advance_signing();
        tokio::task::yield_now().await;
        let recovered = reopened.current().publication(id).unwrap().clone();
        assert!(recovered.stopped);
        assert_eq!(recovered.progress, Progress::Signing);
        assert_eq!(recovered.event(), &retained);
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
        let events = event_owner();
        let publications = Publications::new(store, accounts, events).unwrap();
        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "draft"),
                PublishOptions::default(),
            )
            .unwrap();
        publications.advance_signing();
        wait_for_state(&publication, |state| state.progress == Progress::Accepted).await;
        assert_eq!(publication.current().unwrap().author(), keys.public_key());
        assert!(!has_zero_signature(publication.current().unwrap().event()));
    }

    #[tokio::test]
    async fn a_placeholder_event_keeps_its_id_and_body_through_signing() {
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(UnavailableSigner { keys: keys.clone() }))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            event_owner(),
        )
        .unwrap();
        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "offline"),
                fixed([relay("wss://send.example")]),
            )
            .unwrap();
        let placeholder = publication.current().unwrap().event().clone();
        assert!(has_zero_signature(&placeholder));
        assert!(
            placeholder.created_at.as_secs() > 0,
            "publish fixed created_at"
        );

        accounts
            .replace_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        publications.advance_signing();
        wait_for_state(&publication, |state| state.progress == Progress::Accepted).await;
        let signed = publication.current().unwrap().event().clone();
        assert_eq!(signed.id, placeholder.id);
        assert_eq!(signed.pubkey, placeholder.pubkey);
        assert_eq!(signed.created_at, placeholder.created_at);
        assert_eq!(signed.kind, placeholder.kind);
        assert_eq!(signed.tags, placeholder.tags);
        assert_eq!(signed.content, placeholder.content);
        assert!(!has_zero_signature(&signed));
        let sends = publications.current().test_pending_sends();
        assert_eq!(sends.len(), 1);
        assert!(sends[0].event().verify_id());
        assert!(sends[0].event().verify_signature());
    }

    #[tokio::test]
    async fn a_restart_signs_the_same_event() {
        let store = MemoryPublicationStore::new();
        let keys = Keys::generate();
        let offline = Accounts::new();
        offline
            .add_signer(Arc::new(UnavailableSigner { keys: keys.clone() }))
            .unwrap();
        offline.select_account(keys.public_key()).unwrap();
        let before = Publications::new(store.clone(), offline, event_owner()).unwrap();
        let id = before
            .publish(
                EventBuilder::new(Kind::TextNote, "survives a restart")
                    .tag(Tag::parse(["t", "durable"]).unwrap())
                    .custom_created_at(Timestamp::from_secs(7)),
                PublishOptions::default(),
            )
            .unwrap()
            .id();
        let retained = before.current().publication(id).unwrap().event().clone();
        assert!(has_zero_signature(&retained));
        drop(before);

        let accounts = Accounts::new();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();
        let after = Publications::new(store.clone(), accounts, event_owner()).unwrap();
        assert_eq!(after.current().publication(id).unwrap().event(), &retained);
        let publication = after.publication(id);
        after.advance_signing();
        wait_for_state(&publication, |state| state.progress == Progress::Accepted).await;
        let signed = publication.current().unwrap().event().clone();
        assert_eq!(signed.id, retained.id);
        assert_eq!(signed.pubkey, retained.pubkey);
        assert_eq!(signed.created_at, retained.created_at);
        assert_eq!(signed.kind, retained.kind);
        assert_eq!(signed.tags, retained.tags);
        assert_eq!(signed.content, retained.content);
        assert!(!has_zero_signature(&signed));
        drop(publication);
        drop(after);

        let reopened = Publications::new(store, Accounts::new(), event_owner()).unwrap();
        assert_eq!(reopened.current().publication(id).unwrap().event(), &signed);
    }

    #[tokio::test]
    async fn a_signing_failure_retains_the_placeholder_event() {
        struct Refusing(Keys);
        impl Signer for Refusing {
            fn public_key(&self) -> PublicKey {
                self.0.public_key()
            }
            fn availability(&self) -> SignerAvailability {
                SignerAvailability::Available
            }
            fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
                Err(SignerError::new("refused"))
            }
        }
        let accounts = Accounts::new();
        let keys = Keys::generate();
        accounts
            .add_signer(Arc::new(Refusing(keys.clone())))
            .unwrap();
        accounts.select_account(keys.public_key()).unwrap();
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, event_owner()).unwrap();
        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "refused"),
                PublishOptions::default(),
            )
            .unwrap();
        let retained = publication.current().unwrap().event().clone();
        assert!(has_zero_signature(&retained));
        publications.advance_signing();
        wait_for_state(&publication, |state| {
            matches!(state.error(), Some(PublicationError::Signing(_)))
        })
        .await;
        assert_eq!(publication.current().unwrap().event(), &retained);
    }

    #[test]
    fn unsigned_selected_account_without_a_signer_is_not_admitted() {
        let store = MemoryPublicationStore::new();
        let accounts = Accounts::new();
        let keys = Keys::generate();
        let account = keys.public_key();
        accounts.add_account(account).unwrap();
        accounts.select_account(account).unwrap();
        let publications = Publications::new(store.clone(), accounts, event_owner()).unwrap();
        let before = publications.current();

        let error = match publications.publish(
            EventBuilder::new(Kind::TextNote, "unsigned without signer"),
            PublishOptions::default(),
        ) {
            Ok(_) => panic!("unsigned publication without a signer was admitted"),
            Err(error) => error,
        };
        assert!(
            matches!(error, PublishError::NoSigner { account: actual, .. } if actual == account)
        );
        assert_eq!(publications.current(), before);

        let signed = signed(&keys, "zero event without signer");
        let zero = Event::new(
            signed.id,
            signed.pubkey,
            signed.created_at,
            signed.kind,
            signed.tags,
            signed.content,
            Signature::from_byte_array([0; 64]),
        );
        let error = match publications.publish(zero, PublishOptions::default()) {
            Ok(_) => panic!("all-zero Event without a signer was admitted"),
            Err(error) => error,
        };
        assert!(
            matches!(error, PublishError::NoSigner { account: actual, .. } if actual == account)
        );
        assert_eq!(publications.current(), before);

        let reopened = Publications::new(store, Accounts::new(), event_owner()).unwrap();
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
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, event_owner()).unwrap();

        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "unsigned while unavailable"),
                PublishOptions::default(),
            )
            .unwrap();
        publications.advance_signing();
        assert_eq!(publication.current().unwrap().progress, Progress::Signing);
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
        let initial = Publications::new(store.clone(), recovered_accounts, event_owner()).unwrap();
        let id = initial
            .publish(
                EventBuilder::new(Kind::TextNote, "recovered draft"),
                PublishOptions::default(),
            )
            .unwrap()
            .id();
        assert_eq!(
            initial.current().publication(id).unwrap().progress,
            Progress::Signing
        );
        drop(initial);

        let accounts = Accounts::new();
        accounts.add_account(keys.public_key()).unwrap();
        let publications = Publications::new(store, accounts.clone(), event_owner()).unwrap();
        let publication = publications.publication(id);
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys.clone())))
            .unwrap();

        wait_for_state(&publication, |state| state.progress == Progress::Accepted).await;
        assert!(!has_zero_signature(publication.current().unwrap().event()));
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
        let publications =
            Publications::new(MemoryPublicationStore::new(), accounts, event_owner()).unwrap();

        let alice_publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "alice waits"),
                PublishOptions {
                    account: Some(alice.public_key()),
                    ..PublishOptions::default()
                },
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
            .publish(
                EventBuilder::new(Kind::TextNote, "bob proceeds"),
                PublishOptions {
                    account: Some(bob.public_key()),
                    ..PublishOptions::default()
                },
            )
            .unwrap();
        wait_for_state(&bob_publication, |state| {
            state.progress == Progress::Accepted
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
            alice_publication.publications.condition(),
            Condition::Failed(_)
        ));
        assert_eq!(
            alice_publication.current().unwrap().progress,
            Progress::Signing
        );
    }

    #[test]
    fn routed_work_is_never_terminal_and_wrong_event_cannot_settle_a_delivery() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "routed");
        let routed = publications
            .publish(event.clone(), PublishOptions::default())
            .unwrap();
        publications.advance_event_acceptance();
        assert!(!routed.current().unwrap().is_terminal());
        assert!(!routed.current().unwrap().all_destinations_accepted());

        let relay = relay("wss://one.example");
        let explicit = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        publications.advance_event_acceptance();
        assert_eq!(
            publications.inject_answer_for_test(
                explicit.id(),
                relay,
                EventId::from_byte_array([7; EventId::LEN]),
                Sent::Accepted {
                    message: String::new(),
                }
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
        let route = TestRoute::new([relay.clone()]);
        publications.install_routing(route.routing());
        let publication = publications
            .publish(event.clone(), PublishOptions::default())
            .unwrap();
        publications.advance_event_acceptance();
        let state = publication.current().unwrap();
        assert!(
            state
                .destinations()
                .any(|destination| destination == &relay)
        );
        assert_eq!(state.answer(&relay), None);
        assert_eq!(publications.current().test_pending_sends().len(), 1);
        publications
            .inject_answer_for_test(
                publication.id(),
                relay,
                event.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();
        assert!(publications.current().test_pending_sends().is_empty());
        assert!(!publication.current().unwrap().is_terminal());
    }

    #[tokio::test]
    async fn route_acquires_destinations_before_acceptance_and_keeps_one_answer_per_relay() {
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
            event_owner(),
        )
        .unwrap();
        let r1 = relay("wss://r1.example");
        let r2 = relay("wss://r2.example");
        let route = TestRoute::new([r1.clone()]);
        publications.install_routing(route.routing());
        let publication = publications
            .publish(
                EventBuilder::new(Kind::TextNote, "route before signing"),
                PublishOptions::default(),
            )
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
        assert_eq!(publication.current().unwrap().answers().count(), 0);
        assert!(publications.current().test_pending_sends().is_empty());

        route.set([r1.clone(), r2.clone()]);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let state = publication.current().unwrap();
                if state.destinations().count() == 2 {
                    assert_eq!(state.answers().count(), 0);
                    assert!(state.destinations().any(|destination| destination == &r1));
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
        wait_for_state(&publication, |state| state.progress == Progress::Accepted).await;
        assert_eq!(publication.current().unwrap().answers().count(), 0);
        assert_eq!(publications.current().test_pending_sends().len(), 2);
    }

    #[tokio::test]
    async fn stopping_one_routed_publication_closes_only_its_route() {
        let publications = owner(MemoryPublicationStore::new());
        let first_relay = relay("wss://first.example");
        let later_relay = relay("wss://later.example");
        let value = Value::new(vec![first_relay.clone()]);
        let active = Arc::new(AtomicUsize::new(0));
        let routing = Routing::new();
        routing
            .install(Routers::new().with(CountingRouter {
                value: value.clone(),
                active: Arc::clone(&active),
            }))
            .unwrap();
        publications.install_routing(routing);
        let first = publications
            .publish(
                signed(&Keys::generate(), "first routed"),
                PublishOptions::default(),
            )
            .unwrap();
        let second = publications
            .publish(
                signed(&Keys::generate(), "second routed"),
                PublishOptions::default(),
            )
            .unwrap();
        assert_eq!(active.load(Ordering::SeqCst), 2);
        assert!(first.route().is_some());
        assert!(second.route().is_some());

        first.stop().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while active.load(Ordering::SeqCst) != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the stopped publication retained route work");
        assert!(first.route().is_none());
        assert!(second.route().is_some());
        value
            .set(vec![first_relay.clone(), later_relay.clone()])
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if second
                    .current()
                    .unwrap()
                    .destinations()
                    .any(|relay| relay == &later_relay)
                {
                    return;
                }
                assert!(second.changed().await);
            }
        })
        .await
        .expect("the retained route did not grow");
        assert_eq!(first.current().unwrap().destinations().count(), 1);
        assert!(
            first
                .current()
                .unwrap()
                .destinations()
                .all(|relay| relay != &later_relay)
        );
        second.stop().unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while active.load(Ordering::SeqCst) != 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the second stopped publication retained route work");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_between_route_construction_and_insertion_releases_route_work() {
        let publications = owner(MemoryPublicationStore::new());
        let publication = publications
            .publish(
                signed(&Keys::generate(), "stop during route installation"),
                PublishOptions::default(),
            )
            .unwrap();
        let active = Arc::new(AtomicUsize::new(0));
        let routing = Routing::new();
        routing
            .install(Routers::new().with(CountingRouter {
                value: Value::new(vec![relay("wss://install-race.example")]),
                active: Arc::clone(&active),
            }))
            .unwrap();
        *publications
            .inner
            .routing
            .lock()
            .expect("Publications lock poisoned") = Some(routing);
        let description = publication.current().unwrap().routed_description().unwrap();
        let (entered, observed_entry) = mpsc::channel();
        let (release, released) = mpsc::channel();
        publications.pause_after_next_route_build_with(TransitionPause {
            entered,
            release: Mutex::new(released),
        });

        let installing = publications.clone();
        let id = publication.id();
        let install = tokio::task::spawn_blocking(move || {
            installing.install_route(id, &description);
        });
        let serialization_held = observed_entry
            .recv_timeout(std::time::Duration::from_secs(1))
            .expect("route installation did not reach the construction gap");
        assert!(
            !serialization_held,
            "route construction unexpectedly retained the transition lock"
        );
        assert_eq!(active.load(Ordering::SeqCst), 1);

        publication.stop().unwrap();
        assert_eq!(active.load(Ordering::SeqCst), 1);
        release.send(()).unwrap();
        install.await.unwrap();

        assert!(publication.current().unwrap().stopped);
        assert!(publication.route().is_none());
        assert_eq!(active.load(Ordering::SeqCst), 0);
        assert!(
            publications
                .inner
                .route_tasks
                .lock()
                .expect("Publications route-task lock poisoned")
                .get(&id)
                .is_none()
        );
    }

    #[tokio::test]
    async fn recovery_rebuilds_routes_without_losing_acquired_or_completed_delivery() {
        let store = MemoryPublicationStore::new();
        let first = owner(store.clone());
        let fallback = relay("wss://fallback.example");
        let ordinary = relay("wss://ordinary.example");
        let fallback_route = TestRoute::new([fallback.clone()]);
        first.install_routing(fallback_route.routing());
        let event = signed(&Keys::generate(), "rebuild discovery");
        let id = first
            .publish(event.clone(), PublishOptions::default())
            .unwrap()
            .id();
        first.advance_event_acceptance();
        first
            .inject_answer_for_test(
                id,
                fallback.clone(),
                event.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();

        let reopened = owner(store);
        let ordinary_route = TestRoute::new([ordinary.clone()]);
        reopened.install_routing(ordinary_route.routing());
        let state = reopened.publication(id).current().unwrap();
        assert_eq!(state.destinations().count(), 2);
        assert_eq!(
            state.answer(&fallback),
            Some(&Sent::Accepted {
                message: String::new()
            })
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
            .publish(event, PublishOptions::default())
            .unwrap();
        publications.advance_event_acceptance();
        assert!(publications.current().test_pending_sends().is_empty());

        let relay = relay("wss://unconfirmed.example");
        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "lost route acquisition acknowledgement",
        )));
        let mut owner_changes = publications.subscribe_changes();
        route.set([relay]);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !matches!(publication.publications.condition(), Condition::Failed(_)) {
                owner_changes.changed().await.unwrap();
            }
        })
        .await
        .expect("failed route acquisition was not observed");

        assert!(matches!(
            publication.publications.condition(),
            Condition::Failed(error)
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
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap()
            .id();

        publications.advance_event_acceptance();
        let reopened = publications.publication(id);
        assert!(reopened.current().is_some());
        assert_eq!(publications.current().test_pending_sends().len(), 1);
        publications
            .inject_answer_for_test(
                id,
                relay,
                event.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
            .unwrap();
        assert!(reopened.current().unwrap().is_terminal());
    }

    #[test]
    fn repeated_signed_bytes_create_independent_publications_and_demands() {
        let publications = owner(MemoryPublicationStore::new());
        let event = signed(&Keys::generate(), "same bytes");
        let relay = relay("wss://one.example");
        let first = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        let second = publications
            .publish(event.clone(), fixed([relay.clone()]))
            .unwrap();
        assert_ne!(first.id(), second.id());
        publications.advance_event_acceptance();
        assert_eq!(publications.current().test_pending_sends().len(), 2);
        publications
            .inject_answer_for_test(
                first.id(),
                relay,
                event.id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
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
        let events = event_owner();
        let publications = Publications::new(store, accounts, events.clone()).unwrap();
        let relay = relay("wss://one.example");
        let publication = publications
            .publish(
                EventBuilder::new(Kind::Metadata, "first update")
                    .custom_created_at(Timestamp::from_secs(1)),
                fixed([relay.clone()]),
            )
            .unwrap();
        publications.advance_signing();
        publications.advance_signing();
        wait_for_state(&publication, |state| state.progress == Progress::Accepted).await;
        let first_id = publication.current().unwrap().event().id;
        let winner = EventBuilder::new(Kind::Metadata, "newer winner")
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap();
        events
            .accept([winner.clone()], Source::Local)
            .into_iter()
            .next()
            .unwrap()
            .unwrap();
        publications.advance_event_acceptance();

        let state = publication.current().unwrap();
        assert_eq!(state.event().id, first_id);
        assert_eq!(
            publications.current().test_pending_sends()[0].event().id,
            first_id
        );
        assert_eq!(
            events
                .watch(vec![
                    Filter::new().kind(Kind::Metadata).author(keys.public_key())
                ])
                .unwrap()
                .1
                .first()
                .map(|record| record.event().id),
            Some(winner.id)
        );
        publications
            .inject_answer_for_test(
                publication.id(),
                relay,
                first_id,
                Sent::Accepted {
                    message: String::new(),
                },
            )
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
        let events = event_owner();
        let publications = Publications::new(store, accounts, events.clone()).unwrap();
        let relay = relay("wss://one.example");
        let first = publications
            .publish(
                EventBuilder::new(Kind::Metadata, "first")
                    .custom_created_at(Timestamp::from_secs(1)),
                fixed([relay.clone()]),
            )
            .unwrap();
        let second = publications
            .publish(
                EventBuilder::new(Kind::Metadata, "second")
                    .custom_created_at(Timestamp::from_secs(2)),
                fixed([relay.clone()]),
            )
            .unwrap();
        publications.advance_signing();
        publications.advance_signing();
        wait_for_state(&first, |state| !has_zero_signature(state.event())).await;
        wait_for_state(&second, |state| !has_zero_signature(state.event())).await;
        publications.advance_event_acceptance();
        let first_event = first.current().unwrap().event().id;
        let second_event = second.current().unwrap().event().id;

        assert_ne!(first.id(), second.id());
        assert_ne!(first_event, second_event);
        assert_eq!(publications.current().test_pending_sends().len(), 2);
        assert_eq!(
            events
                .watch(vec![
                    Filter::new().kind(Kind::Metadata).author(keys.public_key())
                ])
                .unwrap()
                .1
                .first()
                .map(|record| record.event().id),
            Some(second_event)
        );
        publications
            .inject_answer_for_test(
                first.id(),
                relay,
                first_event,
                Sent::Accepted {
                    message: String::new(),
                },
            )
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
        let events = event_owner();
        let publications = Publications::new(store, Accounts::new(), events).unwrap();
        let error = match publications.publish(
            signed(&Keys::generate(), "maybe"),
            PublishOptions::default(),
        ) {
            Err(error) => error,
            Ok(_) => panic!("must report uncertainty"),
        };
        let PublishError::Indeterminate { id, .. } = error else {
            panic!("expected indeterminate")
        };
        assert!(publications.current().publication(id).is_none());
        drop(publications);

        let recovered_events = event_owner();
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
        let error = publications.publish(
            signed(&Keys::generate(), "maybe absent"),
            PublishOptions::default(),
        );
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
        let publications = Publications::new(store.clone(), accounts, event_owner()).unwrap();
        let route = TestRoute::new([relay("wss://destination.example")]);
        publications.install_routing(route.routing());
        publications
            .publish(
                EventBuilder::new(Kind::TextNote, "encoding"),
                PublishOptions::default(),
            )
            .unwrap();

        let encoded = encode_store_state(&store.read().unwrap()).unwrap();
        let wire: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
        let destination = &wire["publications"][0]["destinations"][0];
        assert_eq!(
            destination,
            &serde_json::Value::String("wss://destination.example".to_string()),
            "a destination is a plain relay URL, not a router-annotated object"
        );
    }
}
