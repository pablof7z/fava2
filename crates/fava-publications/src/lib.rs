//! Durable publication intents and their retained events.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_event_builder::{BuildError, Publishable};
use fava_event_model::{EventCallback, EventIntentionCallback, EventStopCallback, EventWithRelays};
use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, PublicKey, RelayUrl, Signature};
use fava_relay::{Relay, SendHandle, SendOutcome, SendReply};
use fava_routing::{FavaRouting, RouteRequest};
use fava_scope::{Scope, Session};
use fava_signer::{SignError, Signer};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

/// Stable identity allocated once, at [`FavaPublications::publish`], for one publication intent.
///
/// Built from the current wall-clock time in nanoseconds and an in-process counter, so it is
/// unique within one process but not a guaranteed chronological order: if the wall clock ever
/// moves backward, a later-created id can sort before an earlier one. `BTreeMap<PublicationId, _>`
/// iterates in this ordering, not in creation order. Its `Display` renders as 32 lowercase hex
/// characters, which is also its serialized form (a JSON string, because `serde_json::Value`
/// cannot hold a 128-bit integer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "uniffi",
    derive(::uniffi::Object),
    ::uniffi::export(Display, Eq, Hash)
)]
pub struct PublicationId(u128);

impl Serialize for PublicationId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PublicationId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.len() != 32 {
            return Err(serde::de::Error::custom(
                "a publication id is 32 hex digits",
            ));
        }
        u128::from_str_radix(&text, 16)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

impl PublicationId {
    fn allocate() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        Self(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before unix epoch")
                .as_nanos()
                << 32
                | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32),
        )
    }
}

impl fmt::Display for PublicationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// One relay's first answer to a publication attempt.
///
/// [`FavaPublications::answer`] records only the *first* answer it sees for a given relay; a later
/// call for a relay that already has an answer leaves this value unchanged (see that method's
/// docs for what it still does on the durable record).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayAnswer {
    /// The relay stored the event. The relay joins the relays the event is emitted with
    /// ([`fava_event_model::EventWithRelays`]).
    Accepted {
        /// The relay's own human-readable response text.
        message: String,
    },
    /// The relay declined the event. It stays out of the relays the event is emitted with.
    Refused {
        /// The relay's own human-readable response text.
        message: String,
    },
}

/// The relay's verdict, then its own text when it sent some: `accepted`, `refused: blocked`.
impl fmt::Display for RelayAnswer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (verdict, message) = match self {
            Self::Accepted { message } => ("accepted", message),
            Self::Refused { message } => ("refused", message),
        };
        formatter.write_str(verdict)?;
        if !message.is_empty() {
            write!(formatter, ": {message}")?;
        }
        Ok(())
    }
}

/// One relay of a publication and where delivery to it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayDelivery {
    /// The relay.
    pub relay: RelayUrl,
    /// Its first answer, or `None` while it has not answered.
    pub answer: Option<RelayAnswer>,
    /// Whether local delivery gave up after reaching the attempt limit without an answer.
    pub gave_up: bool,
}

impl RelayDelivery {
    /// What to tell the user: the answer as [`RelayAnswer`] displays it, `gave up`, or `waiting`.
    pub fn status(&self) -> String {
        match &self.answer {
            Some(answer) => answer.to_string(),
            None if self.gave_up => "gave up".to_owned(),
            None => "waiting".to_owned(),
        }
    }
}

/// All durable facts of one independently resumable publication intent.
///
/// A store's `save`/`load` round-trips this whole value (it derives `Serialize`/`Deserialize`);
/// nothing about a publication is persisted partially. Exposed through [`PublicationState::record`]
/// and passed to [`PublicationStore::save`] on every durable change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct PublicationRecord {
    /// This publication's stable identity, allocated once at [`FavaPublications::publish`].
    pub id: PublicationId,
    /// The event itself. Unsigned until a signer signs it during delivery.
    pub event: Arc<Event>,
    /// The session that published this event: the publishing scope's session key. It can differ
    /// from the event's author, because you can republish someone else's event. `None` when the
    /// scope had no session.
    pub session: Option<PublicKey>,
    /// Every relay this publication is intended to reach, including relays discovered later by
    /// routing. This is the authoritative plan; the shared event cache holds a temporary
    /// intended-relay projection for read admission. Never shrinks on its own.
    pub targets: BTreeSet<RelayUrl>,
    /// Each relay's first recorded answer, keyed by relay URL (see [`RelayAnswer`]). A relay can
    /// appear here even if it was never added to `targets`.
    pub answers: BTreeMap<RelayUrl, RelayAnswer>,
    /// Target relays where local delivery gave up after reaching the attempt limit once another
    /// relay accepted the event. Removed if a late factual answer arrives in `answers`.
    pub gave_up: BTreeSet<RelayUrl>,
    /// Whether the router-discovered target set can still grow. `true` immediately when the
    /// publishing scope names an exclusive relay set (routing never runs); otherwise flips to
    /// `true` once routing reports it has no more relays to add.
    pub routing_finished: bool,
    /// Whether the app ended this publication's delivery via [`FavaPublications::stop`].
    pub stopped: bool,
}

impl PublicationRecord {
    /// Whether delivery has ended: explicitly stopped, or signed with routing finished and
    /// every target answered or given up on. Stores can use this fact to choose terminal-record
    /// retention.
    pub fn is_terminal(&self) -> bool {
        self.stopped
            || (self.event.sig.is_some()
                && self.routing_finished
                && self.unanswered_relays().next().is_none())
    }

    /// The relays whose answer is `Accepted`: `answers` keys with an acceptance.
    pub fn accepted_relays(&self) -> BTreeSet<RelayUrl> {
        self.answers
            .iter()
            .filter(|(_, answer)| matches!(answer, RelayAnswer::Accepted { .. }))
            .map(|(relay, _)| relay.clone())
            .collect()
    }

    /// The event with the relays that accepted it, as emitted to fava-events.
    fn with_accepted(&self) -> EventWithRelays {
        EventWithRelays {
            event: Arc::clone(&self.event),
            relays: self.accepted_relays(),
        }
    }

    /// Each relay of this publication once, in relay order, with its factual answer or give-up
    /// flag: the `targets`, any relay that answered without being a target, and any gave-up relay.
    pub fn deliveries(&self) -> Vec<RelayDelivery> {
        let relays: BTreeSet<&RelayUrl> = self
            .targets
            .iter()
            .chain(self.answers.keys())
            .chain(self.gave_up.iter())
            .collect();
        relays
            .into_iter()
            .map(|relay| {
                let answer = self.answers.get(relay).cloned();
                let gave_up = answer.is_none() && self.gave_up.contains(relay);
                RelayDelivery {
                    relay: relay.clone(),
                    answer,
                    gave_up,
                }
            })
            .collect()
    }

    /// Every target relay still awaiting delivery or a factual answer: `targets` minus `answers`
    /// keys and minus `gave_up`.
    pub fn unanswered_relays(&self) -> impl Iterator<Item = &RelayUrl> {
        self.targets
            .iter()
            .filter(|relay| !self.answers.contains_key(*relay) && !self.gave_up.contains(*relay))
    }
}

/// Where an event's signature stands, as an app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureState {
    /// The event is signed.
    Signed(Signature),
    /// The signer could not sign it.
    Failed(SignError),
    /// No signature yet and no failure.
    Waiting,
}

/// The signature in hex, the signing failure's text, or `waiting for the signer`.
impl fmt::Display for SignatureState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signed(signature) => write!(formatter, "{signature}"),
            Self::Failed(error) => write!(formatter, "{error}"),
            Self::Waiting => formatter.write_str("waiting for the signer"),
        }
    }
}

/// Current publication progress: its canonical saved record and runtime signing failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct PublicationState {
    /// The complete publication record supplied to the store on durable changes.
    pub record: PublicationRecord,
    /// Why this delivery attempt could not sign. This is not part of the saved record. It
    /// serializes as the error's display text.
    #[serde(serialize_with = "serialize_display")]
    pub signing_error: Option<SignError>,
}

fn serialize_display<T: fmt::Display, S: serde::Serializer>(
    value: &Option<T>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => serializer.collect_str(value),
        None => serializer.serialize_none(),
    }
}

impl PublicationState {
    /// The signature when the event is signed, else the signing failure, else waiting.
    pub fn signature_state(&self) -> SignatureState {
        match (&self.record.event.sig, &self.signing_error) {
            (Some(signature), _) => SignatureState::Signed(*signature),
            (None, Some(error)) => SignatureState::Failed(error.clone()),
            (None, None) => SignatureState::Waiting,
        }
    }
}

/// Physical persistence failure from the selected publication store.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct StoreFailure(String);

impl StoreFailure {
    /// Wraps a store-provided failure message for return from [`PublicationStore::load`] or
    /// [`PublicationStore::save`].
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// Per-intent persistence. The adapter owns its format and retention.
///
/// `fava-publications-store-json`'s `JsonPublicationStore` is the real, durable implementation
/// (one JSON file per publication, keyed by [`PublicationId`]); the crate README's "Using it"
/// examples use a minimal in-memory stand-in to show exactly when these methods are called.
pub trait PublicationStore: Send + Sync + 'static {
    /// Reads every durably stored record once, at [`FavaPublications::open`],
    /// to seed the in-memory ledger. The order of the
    /// returned `Vec` doesn't matter. Returning `Err` aborts construction entirely: no
    /// `FavaPublications` value is produced, so there is nothing yet to call `publish`/`answer`/
    /// `stop`/`publication` on.
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;

    /// Supplies the complete current record for `publication.id`; the adapter chooses its
    /// representation and terminal-record retention. Called every time a publication changes
    /// durably: the first call comes from `publish`, before anything is held in memory; later
    /// calls (from `answer`, `stop`, or delivery's signing/routing progress) run while a shared
    /// records lock is held, so a slow or blocking implementation delays every other call on that
    /// `FavaPublications` value for its duration. See the crate README's "The store contract" section
    /// for exactly which failures reach a caller and which are silently absorbed.
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}

/// A shared store is the store.
impl<S: PublicationStore + ?Sized> PublicationStore for Arc<S> {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        (**self).load()
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        (**self).save(publication)
    }
}

/// The assembled producers that advance saved publication intents.
#[derive(Clone)]
struct Delivery {
    routing: FavaRouting,
    relay_for: Arc<dyn Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>,
}

enum SendResult {
    Answer(SendOutcome),
    GaveUp(SendReply),
}

impl Delivery {
    fn new(
        routing: FavaRouting,
        relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static,
    ) -> Self {
        Self {
            routing,
            relay_for: Arc::new(relay_for),
        }
    }
}

/// A publication could not be admitted by [`FavaPublications::publish`].
#[derive(Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Error), uniffi(flat_error))]
pub enum PublishError {
    /// The resolved scope has nowhere to deliver to: relay work is turned off entirely
    /// (`Scope::uses_relays()` is `false`), or there is neither an exclusive relay set nor a
    /// router in play (`work_relays()` is empty and `uses_routers()` is `false`). Checked before
    /// the store is touched at all, so this never calls `save` and leaves nothing to retry.
    NoDeliveryPath,
    /// The event is unsigned and the scope has no signer to sign it.
    NoSigner,
    /// The builder cannot be finalized: it has no kind.
    Build(BuildError),
    /// The event is unsigned and the scope's signer is not its author, so that signer could not
    /// sign it.
    SignerMismatch {
        /// The key of the scope's signer.
        signer: PublicKey,
        /// The event's author.
        author: PublicKey,
    },
    /// The first `save` of the new record failed. `FavaPublications` retains no in-memory entry for
    /// the attempt, pushes nothing through the `EventCallback`, and starts no delivery
    /// task — but this does not mean the backend has no trace of it at all; whether a failed
    /// `save` left a partial write on disk is the store's own write-atomicity contract.
    Store(StoreFailure),
}

impl fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDeliveryPath => formatter.write_str("publication has no delivery path"),
            Self::NoSigner => formatter.write_str("unsigned event and no signer to sign it"),
            Self::Build(error) => error.fmt(formatter),
            Self::SignerMismatch { signer, author } => write!(
                formatter,
                "signer {signer} cannot sign an event authored by {author}"
            ),
            Self::Store(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PublishError {}

/// Owns independent durable publication intents and supplies their retained records.
///
/// An app hands it one event and a resolved scope through [`publish`](Self::publish); it retains
/// everything about delivering that one event — its targets, each relay's answer, whether
/// routing finished, whether the app stopped it — across restarts, mirroring every durable change
/// to an app-supplied [`PublicationStore`]. `FavaPublications` is a cheap `Clone` handle onto that
/// shared state: all clones see the same records and the same in-flight delivery tasks. See the
/// crate README for the full state model and the store's exact save/load contract.
#[derive(Clone)]
pub struct FavaPublications {
    inner: Arc<Inner>,
}

struct Inner {
    store: Arc<dyn PublicationStore>,
    records: Mutex<BTreeMap<PublicationId, Value<PublicationState>>>,
    emitted: Mutex<Option<EventCallback>>,
    stopped: Mutex<Option<EventStopCallback>>,
    intended: Mutex<Option<EventIntentionCallback>>,
    delivery: Mutex<Option<Delivery>>,
    running: Mutex<BTreeMap<PublicationId, CancellationToken>>,
    /// The signer each unsigned publication uses while signing is pending or in flight, in memory
    /// only. Removed immediately once signing settles, on `stop`, or on delivery exit/panic.
    /// After a restart an unsigned publication gets its signer from
    /// [`bind_signer`](FavaPublications::bind_signer).
    signers: Mutex<BTreeMap<PublicationId, Arc<dyn Signer>>>,
    shutdown: CancellationToken,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

struct DeliveryGuard {
    inner: Weak<Inner>,
    id: PublicationId,
}

impl Drop for DeliveryGuard {
    fn drop(&mut self) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let publications = FavaPublications { inner };
        if std::thread::panicking() {
            let dropped_signer = {
                let mut signers = publications
                    .inner
                    .signers
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let mut running = publications
                    .inner
                    .running
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let dropped_signer = signers.remove(&self.id);
                running.remove(&self.id);
                dropped_signer
            };
            drop(dropped_signer);
        } else {
            publications.finish_delivery(self.id);
        }
    }
}

impl FavaPublications {
    /// Opens stored intents without any delivery assembly: nothing about signers, routing or
    /// relays is involved. Loading emits no records and starts no delivery work.
    /// Attach event delivery with [`on_event`](Self::on_event), then either report relay
    /// results through [`answer`](Self::answer) or call [`start_delivery`](Self::start_delivery).
    /// Needs no Tokio runtime.
    ///
    /// Calls `store.load()` once to seed the in-memory ledger; a load failure aborts construction
    /// and no `FavaPublications` value is produced.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::collections::BTreeSet;
    /// use std::sync::{Arc, Mutex, Weak};
    ///
    /// use fava_event_builder::EventBuilder;
    /// use fava_publications::{
    ///     PublicationRecord, PublicationStore, FavaPublications, RelayAnswer, StoreFailure,
    /// };
    /// use fava_scope::Scope;
    /// use fava_test_support::TestAccount;
    /// use fava_primitives::{KIND_METADATA, RelayUrl};
    ///
    /// #[derive(Clone, Default)]
    /// struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
    ///
    /// impl PublicationStore for MemoryStore {
    ///     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
    ///         Ok(self.0.lock().unwrap().clone())
    ///     }
    ///     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
    ///         let mut records = self.0.lock().unwrap();
    ///         records.retain(|record| record.id != publication.id);
    ///         records.push(publication.clone());
    ///         Ok(())
    ///     }
    /// }
    ///
    /// let publications = FavaPublications::open(MemoryStore::default()).unwrap();
    /// publications.on_event(Arc::new(|_record| {}));
    ///
    /// let relay = RelayUrl::parse("wss://relay.example").unwrap();
    /// let alice = TestAccount::new("alice");
    /// let event = Arc::new(EventBuilder::new().kind(KIND_METADATA).set_content("profile").finalize(alice.public_key()).unwrap());
    /// let scope = Scope::default().with_session(alice.signer()).with_exclusive_relays([relay.clone()]);
    ///
    /// // `publish` admits the intent and returns its stable id.
    /// let id = publications.publish(event, scope).unwrap();
    ///
    /// // An unsigned, unanswered publication still has delivery work...
    /// assert!(publications.publication(id).unwrap().snapshot().record.unanswered_relays().any(|r| r == &relay));
    ///
    /// // The app owns relay delivery itself here, so it reports what happened.
    /// publications.answer(
    ///     id,
    ///     relay,
    ///     RelayAnswer::Accepted { message: "ok".into() },
    /// );
    ///
    /// // ...and once answered it stays inspectable by id.
    /// assert!(publications.publication(id).is_some());
    /// ```
    pub fn open(store: impl PublicationStore) -> Result<Self, StoreFailure> {
        let store = Arc::new(store);
        let records = store
            .load()?
            .into_iter()
            .map(|record| {
                (
                    record.id,
                    Value::new(PublicationState {
                        record,
                        signing_error: None,
                    }),
                )
            })
            .collect();
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                records: Mutex::new(records),
                emitted: Mutex::new(None),
                stopped: Mutex::new(None),
                intended: Mutex::new(None),
                delivery: Mutex::new(None),
                running: Mutex::new(BTreeMap::new()),
                signers: Mutex::new(BTreeMap::new()),
                shutdown: CancellationToken::new(),
            }),
        })
    }

    /// Attaches the callback that receives the event ID of each publication
    /// [`stop`](Self::stop) ends. A stop is not a record, so it has its own door. Every clone
    /// shares the callback.
    pub fn on_stop(&self, on_stop: EventStopCallback) {
        *self
            .inner
            .stopped
            .lock()
            .expect("publication callback lock poisoned") = Some(on_stop);
    }

    /// Attaches the callback that receives each published event with the relays that accepted
    /// it: on publish (no relays yet), on signing, and on each new acceptance. Attachment
    /// emits no loaded publications. Every clone shares the callback.
    pub fn on_event(&self, on_record: EventCallback) {
        *self
            .inner
            .emitted
            .lock()
            .expect("publication callback lock poisoned") = Some(on_record);
    }

    /// Attaches the current intended-relay projection. Sets replace previous sets and can
    /// shrink; confirmed relay provenance continues through `on_event`.
    pub fn on_intended_relays(&self, callback: EventIntentionCallback) {
        *self
            .inner
            .intended
            .lock()
            .expect("publication callback lock poisoned") = Some(callback);
    }

    /// Seeds an assembled event cache from unfinished loaded publications before delivery starts.
    /// Opening and attaching callbacks themselves remain silent.
    pub fn restore_events(&self) {
        let records = self
            .inner
            .records
            .lock()
            .expect("publication records lock poisoned");
        let mut restored = BTreeSet::new();
        for value in records.values() {
            let record = &value.snapshot().record;
            if !record.is_terminal() {
                self.emit(record.with_accepted());
                restored.insert(record.event.id);
            }
        }
        for id in restored {
            self.emit_intended(id, &records);
        }
    }

    /// Installs automatic signing, routing and relay delivery, and resumes missing work
    /// for the loaded publications. Loading itself is not an event arrival.
    ///
    /// A restored unsigned publication sits with [`SignError::SignerUnavailable`] until
    /// [`bind_signer`](Self::bind_signer) provides its author's signer.
    /// `routing` discovers relay targets
    /// for a non-exclusive scope, and `relay_for` is a factory called once per `(RelayUrl,
    /// Option<PublicKey>)` pair delivery needs to reach. Spawns a delivery task per record
    /// with unfinished work, so this method must run
    /// inside a Tokio runtime. See the crate README's "Automatic signing, a relay's answer, and
    /// reopening after" section for a full worked example with a real (in-process) transport.
    pub fn start_delivery(
        &self,
        routing: FavaRouting,
        relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static,
    ) {
        *self
            .inner
            .delivery
            .lock()
            .expect("publication delivery lock poisoned") = Some(Delivery::new(routing, relay_for));
        let restored = self
            .inner
            .records
            .lock()
            .expect("publication records lock poisoned")
            .keys()
            .copied()
            .collect::<Vec<_>>();
        for id in restored {
            self.resume(id);
        }
    }

    /// Binds `signer` to every unsigned, unfinished publication authored by its key that has no
    /// signer of its own and has not been refused by one ([`SignError::Signer`]), then resumes
    /// each so a delivery that ended with [`SignError::SignerUnavailable`] signs now. A
    /// publication already bound keeps its signer, so repeating the call, or calling it with
    /// another signer for the same key, changes nothing for work already bound. Nothing is ever
    /// taken back. A delivery that is running and has not yet reached its signing step finds the
    /// signer there.
    pub fn bind_signer(&self, signer: Arc<dyn Signer>) {
        let author = signer.public_key();
        let to_resume = {
            let records = self
                .inner
                .records
                .lock()
                .expect("publication records lock poisoned");
            let mut signers = self
                .inner
                .signers
                .lock()
                .expect("publication signers lock poisoned");
            let mut to_resume = Vec::new();
            for (&id, state) in records.iter() {
                let state = state.snapshot();
                let record = &state.record;
                if record.event.sig.is_none()
                    && record.event.pubkey == author
                    && !record.stopped
                    && !matches!(state.signing_error, Some(SignError::Signer(_)))
                    && let std::collections::btree_map::Entry::Vacant(slot) = signers.entry(id)
                {
                    slot.insert(Arc::clone(&signer));
                    to_resume.push(id);
                }
            }
            to_resume
        };
        for id in to_resume {
            self.resume(id);
        }
    }

    /// Retains one event and the resolved scope that directed it, admitting a new
    /// publication intent. Returns the new [`PublicationId`] on success. A builder is finalized
    /// first, its author the scope's session key unless it has one ([`Publishable`]); an event is
    /// retained as it is. Makes every relay in
    /// `scope`'s exclusive/work relay set a target, saves it through the configured
    /// [`PublicationStore`], pushes the event (with no relays yet) through the `EventCallback`,
    /// and — on a [`FavaPublications`] opened with delivery — starts its delivery task.
    ///
    /// # Errors
    ///
    /// Returns [`PublishError::NoDeliveryPath`] if the scope has nowhere to deliver to (checked
    /// before the store is touched), [`PublishError::Build`] if the builder has no kind,
    /// [`PublishError::NoSigner`] or [`PublishError::SignerMismatch`] if the event is unsigned and
    /// the scope's signer is missing or is not its author (a builder with no session to author it
    /// is `NoSigner` too), or [`PublishError::Store`] if the first `save` itself fails.
    /// Either way, nothing is retained and no id is returned. See [`FavaPublications::open`] for a
    /// full example exercising this method.
    pub fn publish(
        &self,
        event: impl Into<Publishable>,
        scope: Scope,
    ) -> Result<PublicationId, PublishError> {
        if !scope.has_delivery_path() {
            return Err(PublishError::NoDeliveryPath);
        }
        if scope.work_relays().is_empty()
            && scope.uses_routers()
            && self
                .inner
                .delivery
                .lock()
                .expect("publication delivery lock poisoned")
                .as_ref()
                .is_some_and(|delivery| !delivery.routing.can_route())
        {
            return Err(PublishError::NoDeliveryPath);
        }
        let event = match event.into() {
            Publishable::Event(event) => event,
            Publishable::Builder(builder) => {
                let author = scope.session().ok_or(PublishError::NoSigner)?.public_key();
                Arc::new(builder.finalize(author).map_err(PublishError::Build)?)
            }
        };
        let signer = if event.sig.is_none() {
            let signer = scope.signer().ok_or(PublishError::NoSigner)?;
            if signer.public_key() != event.pubkey {
                return Err(PublishError::SignerMismatch {
                    signer: signer.public_key(),
                    author: event.pubkey,
                });
            }
            Some(Arc::clone(signer))
        } else {
            None
        };
        let targets = scope.work_relays().clone();
        let routing_finished = !scope.uses_routers();
        let publication = PublicationRecord {
            id: PublicationId::allocate(),
            event,
            session: scope.session().map(Session::public_key),
            targets,
            answers: BTreeMap::new(),
            gave_up: BTreeSet::new(),
            routing_finished,
            stopped: false,
        };
        self.inner
            .store
            .save(&publication)
            .map_err(PublishError::Store)?;
        let id = publication.id;
        if let Some(signer) = signer {
            self.inner
                .signers
                .lock()
                .expect("publication signers lock poisoned")
                .insert(id, signer);
        }
        {
            let mut records = self
                .inner
                .records
                .lock()
                .expect("publication records lock poisoned");
            records.insert(
                id,
                Value::new(PublicationState {
                    record: publication.clone(),
                    signing_error: None,
                }),
            );
            self.emit(publication.with_accepted());
            self.emit_intended(publication.event.id, &records);
        }
        self.resume(id);
        Ok(id)
    }

    /// Returns a read-only live view of one retained publication, or `None` for an unknown ID.
    /// Read its snapshot, await `changed()`, then reread current progress.
    pub fn publication(&self, id: PublicationId) -> Option<Live<PublicationState>> {
        self.inner
            .records
            .lock()
            .expect("publication records lock poisoned")
            .get(&id)
            .map(Value::live)
    }

    /// Returns read-only live views of every currently retained publication (restored and
    /// in-session), ordered by [`PublicationId`].
    pub fn publications(&self) -> Vec<Live<PublicationState>> {
        self.inner
            .records
            .lock()
            .expect("publication records lock poisoned")
            .values()
            .map(Value::live)
            .collect()
    }

    /// Records one relay's first answer to a publication (see [`RelayAnswer`]). Unknown `id`s are
    /// silently ignored. Does not check that `relay` is one of the publication's `targets` — any
    /// relay can be answered for, and an `Accepted` answer for a relay outside `targets` still
    /// counts as an accepting relay without adding it to `targets`. Only the *first* answer for
    /// a given relay is kept: calling this again for a relay already in `answers` leaves `answers`
    /// unchanged and emits nothing. A first factual answer
    /// also clears any prior local give-up for `relay`. See [`FavaPublications::open`]'s example
    /// for this in use.
    pub fn answer(&self, id: PublicationId, relay: RelayUrl, answer: RelayAnswer) {
        self.record_answer(id, relay, answer, true);
    }

    fn record_answer(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        answer: RelayAnswer,
        emit_event: bool,
    ) {
        self.change(id, |publication| {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                publication.answers.entry(relay.clone())
            {
                let accepted = matches!(answer, RelayAnswer::Accepted { .. });
                entry.insert(answer);
                publication.gave_up.remove(&relay);
                return emit_event && accepted;
            }
            false
        });
    }

    /// Marks a publication `stopped` and cancels its in-flight delivery task, if any — including a
    /// signing wait still in progress. Its in-memory receipt and recorded answers remain;
    /// terminal persistence follows the store's policy. Unknown `id`s are silently ignored.
    /// [`answer`](Self::answer) keeps working on a
    /// stopped publication afterward: delivery state and the durable record are separate things.
    /// There is no way to resume delivery for a stopped publication from this crate.
    pub fn stop(&self, id: PublicationId) {
        self.update_inner(id, true, |state| {
            state.record.stopped = true;
            false
        });
        if let Some(cancellation) = self
            .inner
            .running
            .lock()
            .expect("publication runners lock poisoned")
            .get(&id)
        {
            cancellation.cancel();
        }
    }

    /// Applies `change` to one record, saves any changes, and emits the event when `change` returns
    /// `true`: it signed the event or recorded a new acceptance. Intended-relay changes are
    /// projected separately, including target additions, refusals, give-ups and stops.
    fn change(&self, id: PublicationId, change: impl FnOnce(&mut PublicationRecord) -> bool) {
        self.update(id, |state| change(&mut state.record));
    }

    fn update(&self, id: PublicationId, update: impl FnOnce(&mut PublicationState) -> bool) {
        self.update_inner(id, false, update);
    }

    fn update_inner(
        &self,
        id: PublicationId,
        clear_signer: bool,
        update: impl FnOnce(&mut PublicationState) -> bool,
    ) {
        let (notification, dropped_signer) = {
            let records = self
                .inner
                .records
                .lock()
                .expect("publication records lock poisoned");
            let Some(value) = records.get(&id) else {
                return;
            };
            let before = value.snapshot();
            let mut state = (*before).clone();
            let emits = update(&mut state);
            if state.record != before.record {
                let _ = self.inner.store.save(&state.record);
            }
            let notification = (state != *before).then(|| {
                value
                    .set_notify_later(state.clone())
                    .expect("retained publication state remains open")
            });
            let dropped_signer = clear_signer.then(|| {
                self.inner
                    .signers
                    .lock()
                    .expect("publication signers lock poisoned")
                    .remove(&id)
            });
            // Keep event/stop handoffs in transition order under the records lock.
            let publication = &state.record;
            if publication.stopped && !before.record.stopped {
                self.emit_intended(publication.event.id, &records);
                let unfinished = records.values().any(|value| {
                    let state = value.snapshot();
                    state.record.event.id == publication.event.id && !state.record.is_terminal()
                });
                if !unfinished {
                    self.emit_stop(publication.event.id);
                }
            } else if emits {
                let event = publication.with_accepted();
                if !publication.stopped || !event.relays.is_empty() {
                    self.emit(event);
                }
            }
            if !publication.stopped
                && (publication.targets != before.record.targets
                    || publication.answers != before.record.answers
                    || publication.gave_up != before.record.gave_up)
            {
                self.emit_intended(publication.event.id, &records);
            }
            (notification, dropped_signer)
        };
        drop(dropped_signer);
        // Progress wakers may immediately read or mutate this owner.
        if let Some(notification) = notification {
            notification.notify();
        }
    }

    fn emit_stop(&self, id: EventId) {
        let callback = self
            .inner
            .stopped
            .lock()
            .expect("publication callback lock poisoned")
            .clone();
        if let Some(callback) = callback {
            callback(id);
        }
    }

    fn emit_intended(
        &self,
        id: EventId,
        records: &BTreeMap<PublicationId, Value<PublicationState>>,
    ) {
        let callback = self
            .inner
            .intended
            .lock()
            .expect("publication callback lock poisoned")
            .clone();
        if let Some(callback) = callback {
            let relays = records
                .values()
                .flat_map(|value| {
                    let state = value.snapshot();
                    let record = &state.record;
                    if record.event.id == id && !record.stopped {
                        record.unanswered_relays().cloned().collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    }
                })
                .collect();
            callback(id, relays);
        }
    }

    fn emit(&self, record: EventWithRelays) {
        let callback = self
            .inner
            .emitted
            .lock()
            .expect("publication callback lock poisoned")
            .clone();
        if let Some(callback) = callback {
            callback(record);
        }
    }

    fn resume(&self, id: PublicationId) {
        if self
            .inner
            .delivery
            .lock()
            .expect("publication delivery lock poisoned")
            .is_none()
        {
            return;
        }
        let cancellation = self.inner.shutdown.child_token();
        let mut running = self
            .inner
            .running
            .lock()
            .expect("publication runners lock poisoned");
        if running.contains_key(&id) {
            return;
        }
        running.insert(id, cancellation.clone());
        drop(running);
        let weak = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            let _guard = DeliveryGuard {
                inner: Weak::clone(&weak),
                id,
            };
            deliver(weak, id, cancellation).await;
        });
    }

    /// Ends a delivery task's run. A signer bound while the task was still running found it
    /// registered and did not start another, so a delivery that ended with
    /// [`SignError::SignerUnavailable`] after that bind resumes here. Reading the record,
    /// updating `signers`, and releasing `running` happen together under the `records` -> `signers`
    /// -> `running` lock order so no `bind_signer` or newly spawned runner can interleave between
    /// them.
    fn finish_delivery(&self, id: PublicationId) {
        let (resume, dropped_signer) = {
            let records = self
                .inner
                .records
                .lock()
                .expect("publication records lock poisoned");
            let mut signers = self
                .inner
                .signers
                .lock()
                .expect("publication signers lock poisoned");
            let mut running = self
                .inner
                .running
                .lock()
                .expect("publication runners lock poisoned");
            running.remove(&id);
            let unavailable = records.get(&id).is_some_and(|value| {
                let state = value.snapshot();
                state.record.event.sig.is_none()
                    && !state.record.stopped
                    && matches!(state.signing_error, Some(SignError::SignerUnavailable(_)))
            });
            if unavailable && signers.contains_key(&id) {
                (true, None)
            } else {
                (false, signers.remove(&id))
            }
        };
        drop(dropped_signer);
        if resume {
            self.resume(id);
        }
    }

    fn record_relay_answer(&self, id: PublicationId, relay: RelayUrl, answer: SendOutcome) {
        // `fava-relay` already emits the accepted event with relay provenance before waking
        // `SendHandle`, so automatic delivery records the receipt without emitting a second time.
        match answer {
            SendOutcome::Accepted { message } => {
                self.record_answer(id, relay, RelayAnswer::Accepted { message }, false);
            }
            SendOutcome::Refused { message } => {
                self.record_answer(id, relay, RelayAnswer::Refused { message }, false);
            }
        }
    }

    fn record_give_up(&self, id: PublicationId, relay: RelayUrl) {
        self.change(id, |publication| {
            if !publication.answers.contains_key(&relay) {
                publication.gave_up.insert(relay);
            }
            false
        });
    }

    fn apply_route(&self, id: PublicationId, route: &fava_routing::Route) -> bool {
        let snapshot = route.snapshot();
        let finished = snapshot.finished();
        self.change(id, |publication| {
            publication.targets.extend(
                snapshot
                    .destinations()
                    .iter()
                    .map(|destination| destination.relay().clone()),
            );
            publication.routing_finished |= finished;
            false
        });
        finished
    }

    fn start_sends(
        &self,
        id: PublicationId,
        event: &Event,
        started: &mut BTreeSet<RelayUrl>,
        sends: &mut tokio::task::JoinSet<Option<(RelayUrl, SendResult)>>,
    ) {
        let Some(delivery) = self
            .inner
            .delivery
            .lock()
            .expect("publication delivery lock poisoned")
            .clone()
        else {
            return;
        };
        let Some(progress) = self.publication(id) else {
            return;
        };
        let state = progress.snapshot();
        let record = &state.record;
        if record.stopped {
            return;
        }
        for relay in record.unanswered_relays().cloned() {
            if started.contains(&relay) {
                continue;
            }
            let relay_handle = (delivery.relay_for)(relay.clone(), record.session);
            started.insert(relay.clone());
            let send = relay_handle.send(event.clone(), record.session);
            let publication = progress.clone();
            sends.spawn(async move {
                wait_for_send(send, publication)
                    .await
                    .map(|result| (relay, result))
            });
        }
    }
}

async fn deliver(weak: Weak<Inner>, id: PublicationId, cancellation: CancellationToken) {
    if cancellation.is_cancelled() {
        return;
    }
    let (initial_event, mut route, mut route_progress) = {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let publications = FavaPublications { inner };
        let Some(progress) = publications.publication(id) else {
            return;
        };
        let state = progress.snapshot();
        let record = &state.record;
        if record.stopped {
            return;
        }
        if state.signing_error.is_some() {
            publications.update(id, |state| {
                state.signing_error = None;
                false
            });
        }
        let mut route = if !record.routing_finished {
            let delivery = publications
                .inner
                .delivery
                .lock()
                .expect("publication delivery lock poisoned")
                .clone();
            delivery.map(|delivery| {
                delivery
                    .routing
                    .route(RouteRequest::publication((*record.event).clone()))
            })
        } else {
            None
        };
        let mut route_progress = route.as_ref().map(|route| route.live());
        if let Some(current) = &route
            && publications.apply_route(id, current)
        {
            route = None;
            route_progress = None;
        }
        (Arc::clone(&record.event), route, route_progress)
    };
    let signing = signed_event(Weak::clone(&weak), id, initial_event);
    tokio::pin!(signing);
    let mut event = None;
    let mut sends = tokio::task::JoinSet::new();
    let mut replies = tokio::task::JoinSet::new();
    let mut started = BTreeSet::new();
    loop {
        if cancellation.is_cancelled() {
            sends.abort_all();
            replies.abort_all();
            return;
        }
        if let Some(event) = &event {
            let Some(inner) = weak.upgrade() else {
                sends.abort_all();
                replies.abort_all();
                return;
            };
            let publications = FavaPublications { inner };
            publications.start_sends(id, event, &mut started, &mut sends);
        }
        if route.is_none() && event.is_some() && sends.is_empty() && replies.is_empty() {
            return;
        }
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => {
                sends.abort_all();
                replies.abort_all();
                return;
            }
            signed = &mut signing, if event.is_none() => {
                let Some(signed) = signed else { return; };
                event = Some(signed);
            }
            changed = async {
                match &mut route_progress {
                    Some(progress) => progress.changed().await.is_ok(),
                    None => std::future::pending().await,
                }
            }, if route.is_some() => {
                if !changed {
                    return;
                }
                if let Some(current) = &route {
                    let Some(inner) = weak.upgrade() else {
                        sends.abort_all();
                        replies.abort_all();
                        return;
                    };
                    let publications = FavaPublications { inner };
                    if publications.apply_route(id, current) {
                        route = None;
                        route_progress = None;
                    }
                }
            }
            answer = sends.join_next(), if !sends.is_empty() => {
                if let Some(Ok(Some((relay, result)))) = answer {
                    let Some(inner) = weak.upgrade() else {
                        sends.abort_all();
                        replies.abort_all();
                        return;
                    };
                    let publications = FavaPublications { inner };
                    match result {
                        SendResult::Answer(outcome) => {
                            publications.record_relay_answer(id, relay, outcome);
                        }
                        SendResult::GaveUp(reply) => {
                            publications.record_give_up(id, relay.clone());
                            replies.spawn(async move { (relay, reply.await) });
                        }
                    }
                }
            }
            answer = replies.join_next(), if !replies.is_empty() => {
                if let Some(Ok((relay, Some(answer)))) = answer {
                    let Some(inner) = weak.upgrade() else {
                        sends.abort_all();
                        replies.abort_all();
                        return;
                    };
                    let publications = FavaPublications { inner };
                    publications.record_relay_answer(id, relay, answer);
                }
            }
        }
    }
}

async fn signed_event(weak: Weak<Inner>, id: PublicationId, event: Arc<Event>) -> Option<Event> {
    if event.sig.is_some() {
        return Some(event.as_ref().clone());
    }
    let author = event.pubkey;
    let signer = {
        let inner = weak.upgrade()?;
        inner
            .signers
            .lock()
            .expect("publication signers lock poisoned")
            .get(&id)
            .cloned()
    };
    let error = match signer {
        None => SignError::SignerUnavailable(author),
        Some(signer) => {
            let result = signer.signature(&event).await;
            drop(signer);
            match result {
                Ok(signature) => {
                    let mut signed = event.as_ref().clone();
                    signed.sig = Some(signature);
                    let inner = weak.upgrade()?;
                    let publications = FavaPublications { inner };
                    let event = signed.clone();
                    publications.update_inner(id, true, |state| {
                        state.record.event = Arc::new(event);
                        true
                    });
                    return Some(signed);
                }
                Err(error) => {
                    if let Some(inner) = weak.upgrade() {
                        let publications = FavaPublications { inner };
                        publications.update_inner(id, true, |state| {
                            state.signing_error = Some(SignError::Signer(error));
                            false
                        });
                    }
                    return None;
                }
            }
        }
    };
    if let Some(inner) = weak.upgrade() {
        let publications = FavaPublications { inner };
        publications.update(id, |state| {
            state.signing_error = Some(error);
            false
        });
    }
    None
}

async fn wait_for_send(
    mut send: SendHandle,
    mut publication: Live<PublicationState>,
) -> Option<SendResult> {
    let mut progress = send.progress();
    loop {
        let attempts = progress.snapshot().attempts;
        let accepted_elsewhere = publication
            .snapshot()
            .record
            .answers
            .values()
            .any(|answer| matches!(answer, RelayAnswer::Accepted { .. }));
        if attempts >= 20 && accepted_elsewhere {
            return Some(SendResult::GaveUp(send.release()));
        }
        tokio::select! {
            answer = &mut send => return answer.map(SendResult::Answer),
            _ = progress.changed() => {},
            changed = publication.changed() => {
                if changed.is_err() {
                    return send.await.map(SendResult::Answer);
                }
            }
        }
    }
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
pub use uniffi::AnyPublicationStore;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava_signer::SignerError;

    #[test]
    fn publication_id_serializes_as_its_hex_text() {
        let id = PublicationId::allocate();
        let value = serde_json::to_value(id).unwrap();
        assert_eq!(value, serde_json::json!(id.to_string()));
        assert_eq!(serde_json::from_value::<PublicationId>(value).unwrap(), id);
        assert!(serde_json::from_value::<PublicationId>(serde_json::json!("12")).is_err());
    }

    fn open(
        store: impl PublicationStore,
        on_record: EventCallback,
    ) -> Result<FavaPublications, StoreFailure> {
        let publications = FavaPublications::open(store)?;
        publications.on_event(on_record);
        Ok(publications)
    }

    fn open_with_delivery(
        store: impl PublicationStore,
        routing: FavaRouting,
        relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static,
        on_record: EventCallback,
    ) -> Result<FavaPublications, StoreFailure> {
        let publications = open(store, on_record)?;
        publications.start_delivery(routing, relay_for);
        Ok(publications)
    }

    fn sink(records: mpsc::UnboundedSender<EventWithRelays>) -> EventCallback {
        Arc::new(move |record| {
            let _ = records.send(record);
        })
    }

    fn discarded() -> EventCallback {
        Arc::new(|_| {})
    }

    fn relay_input(record: EventCallback) -> fava_event_model::EventInput {
        fava_event_model::EventInput {
            record: Arc::new(move |arrival, _| record(arrival)),
            settled: Arc::new(|task| task()),
        }
    }

    /// Waits until `count` `EVENT`s were written to the transport's relays.
    async fn written_events(transport: &MockTransport, count: usize) -> Vec<(RelayUrl, Event)> {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let events = transport.events();
                if events.len() >= count {
                    return events;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("the EVENTs were written")
    }

    use fava_event_builder::EventBuilder;
    use fava_live::{Changes, Value};
    use fava_primitives::Event;
    use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
    use fava_routing::{Destination, Router, RouterObservation, RouterWork, Routers};
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;
    use std::collections::BTreeSet;
    use std::sync::Condvar;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc as std_mpsc;
    use std::time::Duration;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn intended_projection_unions_publications_and_shrinks_with_answers_and_stops() {
        let publications = FavaPublications::open(MemoryStore::default()).unwrap();
        let (sent, projected) = std_mpsc::channel();
        publications
            .on_intended_relays(Arc::new(move |id, relays| sent.send((id, relays)).unwrap()));
        let (stopped, stops) = std_mpsc::channel();
        publications.on_stop(Arc::new(move |id| stopped.send(id).unwrap()));
        let event = Arc::new(
            TestAccount::new("multiple-intentions")
                .note("one event", 1)
                .await,
        );
        let a = RelayUrl::parse("wss://a.example").unwrap();
        let b = RelayUrl::parse("wss://b.example").unwrap();
        let first = publications
            .publish(
                event.clone(),
                Scope::default().with_exclusive_relays([a.clone()]),
            )
            .unwrap();
        assert_eq!(projected.recv().unwrap(), (event.id, [a.clone()].into()));
        let second = publications
            .publish(
                event.clone(),
                Scope::default().with_exclusive_relays([a.clone(), b.clone()]),
            )
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(
            projected.recv().unwrap(),
            (event.id, [a.clone(), b.clone()].into())
        );
        publications.stop(first);
        assert_eq!(
            projected.recv().unwrap(),
            (event.id, [a.clone(), b.clone()].into())
        );
        assert!(stops.try_recv().is_err());
        publications.answer(
            second,
            a,
            RelayAnswer::Accepted {
                message: "ok".into(),
            },
        );
        assert_eq!(projected.recv().unwrap(), (event.id, [b.clone()].into()));
        publications.answer(
            second,
            b,
            RelayAnswer::Refused {
                message: "no".into(),
            },
        );
        assert_eq!(projected.recv().unwrap(), (event.id, BTreeSet::new()));
        publications.stop(second);
        assert_eq!(projected.recv().unwrap(), (event.id, BTreeSet::new()));
        assert_eq!(stops.recv().unwrap(), event.id);
    }

    #[tokio::test]
    async fn progress_wakes_after_commit_and_allows_reentrant_read_and_stop() {
        use std::future::Future;
        use std::task::{Context, Wake, Waker};

        struct Reenter {
            publications: FavaPublications,
            id: PublicationId,
            calls: AtomicUsize,
        }
        impl Wake for Reenter {
            fn wake(self: Arc<Self>) {
                self.wake_by_ref();
            }
            fn wake_by_ref(self: &Arc<Self>) {
                if self.calls.fetch_add(1, Ordering::SeqCst) != 0 {
                    return;
                }
                assert!(self.publications.inner.records.try_lock().is_ok());
                let state = self.publications.publication(self.id).unwrap().snapshot();
                assert_eq!(state.record.answers.len(), 1);
                self.publications.stop(self.id);
                assert!(
                    self.publications
                        .publication(self.id)
                        .unwrap()
                        .snapshot()
                        .record
                        .stopped
                );
            }
        }

        let store = MemoryStore::default();
        let publications = open(store.clone(), discarded()).unwrap();
        let event = TestAccount::new("alice")
            .note("reentrant progress", 1)
            .await;
        let relay = RelayUrl::parse("wss://progress.example").unwrap();
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_exclusive_relays([relay.clone()]),
            )
            .unwrap();
        let mut progress = publications.publication(id).unwrap();
        let same = publications.clone().publication(id).unwrap();
        assert!(progress.ptr_eq(&same));
        let initial = progress.snapshot();
        let reenter = Arc::new(Reenter {
            publications: publications.clone(),
            id,
            calls: AtomicUsize::new(0),
        });
        let waker = Waker::from(reenter.clone());
        let mut context = Context::from_waker(&waker);
        let mut changed = Box::pin(progress.changed());
        assert!(changed.as_mut().poll(&mut context).is_pending());
        publications.answer(
            id,
            relay.clone(),
            RelayAnswer::Refused {
                message: "exact refusal".into(),
            },
        );
        assert!(changed.as_mut().poll(&mut context).is_ready());
        drop(changed);
        assert!(reenter.calls.load(Ordering::SeqCst) > 0);
        assert!(same.snapshot().record.stopped);
        assert!(!initial.record.stopped);
        assert!(initial.record.answers.is_empty());
        assert_eq!(store.load().unwrap(), vec![same.snapshot().record.clone()]);
        let revision = progress.capture().revision();
        publications.answer(
            id,
            relay.clone(),
            RelayAnswer::Accepted {
                message: "ignored repeat".into(),
            },
        );
        assert_eq!(progress.capture().revision(), revision);
        assert_eq!(
            progress.snapshot().record.answers.get(&relay),
            Some(&RelayAnswer::Refused {
                message: "exact refusal".into()
            })
        );
    }

    struct RefusingSigner(PublicKey);
    impl Signer for RefusingSigner {
        fn public_key(&self) -> PublicKey {
            self.0
        }
        fn signature(&self, _: &Event) -> fava_signer::SignerFuture<fava_primitives::Signature> {
            Box::pin(async { Err(SignerError::new("signing declined by Alice")) })
        }
    }

    /// A remote signer that is offline: its sign request never completes.
    struct PendingSigner(PublicKey);
    impl Signer for PendingSigner {
        fn public_key(&self) -> PublicKey {
            self.0
        }
        fn signature(&self, _: &Event) -> fava_signer::SignerFuture<fava_primitives::Signature> {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn signing_failure_is_live_runtime_state_and_leaves_durable_record_resumable() {
        let author = TestAccount::new("alice").public_key();
        let unsigned = Arc::new(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("failure")
                .finalize(author)
                .unwrap(),
        );
        let store = MemoryStore::default();
        let relay_url = RelayUrl::parse("wss://failure.example").unwrap();
        let transport = MockTransport::new();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            store.clone(),
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                unsigned.clone(),
                Scope::default()
                    .with_session(Arc::new(RefusingSigner(author)))
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();
        let mut progress = publications.publication(id).unwrap();
        let initial = progress.snapshot();
        assert!(initial.record.event.sig.is_none());
        assert!(initial.signing_error.is_none());
        let saved = store.load().unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().signing_error.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        let failed = progress.snapshot();
        assert_eq!(
            failed.signing_error,
            Some(SignError::Signer(SignerError::new(
                "signing declined by Alice"
            )))
        );
        assert_eq!(failed.record, initial.record);
        assert!(!failed.record.is_terminal());
        assert_eq!(store.load().unwrap(), saved);
        assert_eq!(transport.relay(&relay_url).connects(), 0);
        let reopened = FavaPublications::open(store).unwrap();
        let restored = reopened.publication(id).unwrap().snapshot();
        assert_eq!(restored.record, failed.record);
        assert!(restored.signing_error.is_none());

        publications.stop(id);
        assert!(progress.snapshot().record.stopped);
        assert!(progress.snapshot().signing_error.is_some());
        let revision = progress.capture().revision();
        publications.answer(
            id,
            relay_url,
            RelayAnswer::Accepted {
                message: "late factual answer".into(),
            },
        );
        assert!(progress.capture().revision() > revision);
        assert!(progress.snapshot().record.stopped);
        assert_eq!(progress.snapshot().record.accepted_relays().len(), 1);
    }

    #[tokio::test]
    async fn existing_delivery_reassembly_clears_the_previous_attempt_error() {
        let author = TestAccount::new("alice").public_key();
        let publications = FavaPublications::open(MemoryStore::default()).unwrap();
        publications.start_delivery(FavaRouting::new(), |_, _| panic!("unsigned event"));
        let event = Arc::new(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("reassemble")
                .finalize(author)
                .unwrap(),
        );
        let id = publications
            .publish(
                event,
                Scope::default()
                    .with_session(Arc::new(RefusingSigner(author)))
                    .with_exclusive_relays([RelayUrl::parse("wss://retry.example").unwrap()]),
            )
            .unwrap();
        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().signing_error.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        // The current-thread delivery task exits in the same poll that reports the error.
        assert!(!publications.inner.running.lock().unwrap().contains_key(&id));
        let failed = progress.snapshot();
        // The new attempt starts clean; its own outcome replaces the refusal.
        publications.start_delivery(FavaRouting::new(), |_, _| panic!("unsigned event"));
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(
                progress.snapshot().signing_error,
                Some(SignError::SignerUnavailable(_))
            ) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(progress.snapshot().record, failed.record);
        assert!(progress.snapshot().record.event.sig.is_none());
        assert!(matches!(failed.signing_error, Some(SignError::Signer(_))));
        publications.stop(id);
    }

    #[derive(Clone, Default)]
    struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

    impl PublicationStore for MemoryStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct RecordingStore(Arc<Mutex<Vec<PublicationRecord>>>);

    impl PublicationStore for RecordingStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }

        fn save(&self, record: &PublicationRecord) -> Result<(), StoreFailure> {
            self.0.lock().unwrap().push(record.clone());
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct FailingUpdatesStore(Arc<AtomicUsize>);

    impl PublicationStore for FailingUpdatesStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }

        fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(())
            } else {
                Err(StoreFailure::new("disk unavailable"))
            }
        }
    }

    #[derive(Clone)]
    struct BlockingUpdateStore {
        records: Arc<Mutex<Vec<PublicationRecord>>>,
        saves: Arc<AtomicUsize>,
        first_update_started: Arc<(Mutex<bool>, Condvar)>,
        release_first_update: Arc<(Mutex<bool>, Condvar)>,
        second_update_started: Arc<Mutex<Option<std_mpsc::Sender<()>>>>,
    }

    impl BlockingUpdateStore {
        fn new(second_update_started: std_mpsc::Sender<()>) -> Self {
            Self {
                records: Arc::default(),
                saves: Arc::new(AtomicUsize::new(0)),
                first_update_started: Arc::new((Mutex::new(false), Condvar::new())),
                release_first_update: Arc::new((Mutex::new(false), Condvar::new())),
                second_update_started: Arc::new(Mutex::new(Some(second_update_started))),
            }
        }

        fn wait_for_first_update(&self) {
            let (started, wake) = &*self.first_update_started;
            let mut started = started.lock().unwrap();
            while !*started {
                started = wake.wait(started).unwrap();
            }
        }

        fn release_first_update(&self) {
            let (released, wake) = &*self.release_first_update;
            *released.lock().unwrap() = true;
            wake.notify_all();
        }
    }

    impl PublicationStore for BlockingUpdateStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.records.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            match self.saves.fetch_add(1, Ordering::SeqCst) {
                1 => {
                    let (started, wake) = &*self.first_update_started;
                    *started.lock().unwrap() = true;
                    wake.notify_all();
                    let (released, wake) = &*self.release_first_update;
                    let mut released = released.lock().unwrap();
                    while !*released {
                        released = wake.wait(released).unwrap();
                    }
                }
                2 => {
                    if let Some(started) = self.second_update_started.lock().unwrap().take() {
                        let _ = started.send(());
                    }
                }
                _ => {}
            }
            let mut records = self.records.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    struct StaticRelay(RelayUrl);

    impl Router for StaticRelay {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            Box::new(StaticRelayWork(self.0.clone()))
        }
    }

    struct StaticRelayWork(RelayUrl);

    impl RouterWork for StaticRelayWork {
        fn routes(&self, _: &[Destination]) -> RouterObservation {
            RouterObservation {
                destinations: vec![Destination {
                    relay: self.0.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                }],
                finished: true,
            }
        }
    }

    struct CountingRouter(Arc<AtomicUsize>);

    impl Router for CountingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::new(StaticRelayWork(
                RelayUrl::parse("wss://unexpected.example").unwrap(),
            ))
        }
    }

    #[derive(Clone)]
    struct RacingRouter {
        observation: Value<RouterObservation>,
        passes: Arc<(Mutex<usize>, Condvar)>,
    }

    impl Router for RacingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            Box::new(RacingWork {
                observation: self.observation.clone(),
                passes: Arc::clone(&self.passes),
            })
        }
    }

    struct RacingWork {
        observation: Value<RouterObservation>,
        passes: Arc<(Mutex<usize>, Condvar)>,
    }

    impl RouterWork for RacingWork {
        fn routes(&self, _: &[Destination]) -> RouterObservation {
            let observation = self.observation.snapshot().as_ref().clone();
            let (passes, wake) = &*self.passes;
            *passes.lock().unwrap() += 1;
            wake.notify_all();
            observation
        }

        fn changes(&self) -> Option<Changes> {
            Some(self.observation.live().changes())
        }
    }

    #[derive(Clone)]
    struct RacingStore {
        records: Arc<Mutex<Vec<PublicationRecord>>>,
        saves: Arc<AtomicUsize>,
        triggered: Arc<AtomicBool>,
        final_observation: Value<RouterObservation>,
        final_state: RouterObservation,
        passes: Arc<(Mutex<usize>, Condvar)>,
    }

    impl PublicationStore for RacingStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.records.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.records.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            drop(records);
            if self.saves.fetch_add(1, Ordering::SeqCst) == 1
                && !self.triggered.swap(true, Ordering::SeqCst)
            {
                self.final_observation
                    .set(self.final_state.clone())
                    .unwrap();
                let (passes, wake) = &*self.passes;
                tokio::task::block_in_place(|| {
                    let mut passes = passes.lock().unwrap();
                    while *passes < 2 {
                        passes = wake.wait(passes).unwrap();
                    }
                });
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn emits_the_event_after_creation_and_each_new_acceptance_only() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event = TestAccount::new("alice").note("emit", 1).await;
        let (emitted, mut records) = mpsc::unbounded_channel();
        let publications = open(MemoryStore::default(), sink(emitted)).unwrap();
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_on_relays([relay.clone()]),
            )
            .unwrap();
        // Published: the intended relay is not in the emitted relays.
        assert!(records.try_recv().unwrap().relays.is_empty());

        let accepted = |message: &str| RelayAnswer::Accepted {
            message: message.into(),
        };
        publications.answer(id, relay.clone(), accepted("stored"));
        assert_eq!(
            records.try_recv().unwrap().relays,
            BTreeSet::from([relay.clone()])
        );
        // A repeat answer carries nothing new for the cache.
        publications.answer(id, relay, accepted("repeated"));
        assert!(records.try_recv().is_err());
    }

    #[tokio::test]
    async fn refusals_target_additions_and_routing_progress_emit_nothing() {
        let (refusing, added) = (
            RelayUrl::parse("wss://refusing.example").unwrap(),
            RelayUrl::parse("wss://added.example").unwrap(),
        );
        let event = TestAccount::new("alice").note("quiet", 1).await;
        let (emitted, mut records) = mpsc::unbounded_channel();
        let publications = open(MemoryStore::default(), sink(emitted)).unwrap();
        let route_request = RouteRequest::publication(event.clone());
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_on_relays([refusing.clone()]),
            )
            .unwrap();
        records.try_recv().unwrap();
        publications.answer(
            id,
            refusing,
            RelayAnswer::Refused {
                message: "no".into(),
            },
        );
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(RacingRouter {
            observation: Value::new(RouterObservation {
                destinations: vec![Destination {
                    relay: added.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                }],
                finished: false,
            }),
            passes: Arc::default(),
        }));
        assert!(!publications.apply_route(id, &routing.route(route_request)));
        assert!(
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .targets
                .contains(&added)
        );
        assert!(records.try_recv().is_err());
    }

    #[tokio::test]
    async fn stop_emits_the_event_id_and_afterwards_only_a_confirmation() {
        let (refusing, confirming) = (
            RelayUrl::parse("wss://refusing.example").unwrap(),
            RelayUrl::parse("wss://confirming.example").unwrap(),
        );
        let event = TestAccount::new("alice").note("stop", 1).await;
        let event_id = event.id;
        let (emitted, mut records) = mpsc::unbounded_channel();
        let publications = open(MemoryStore::default(), sink(emitted)).unwrap();
        let (stops, mut stopped) = mpsc::unbounded_channel();
        publications.on_stop(Arc::new(move |id| stops.send(id).unwrap()));
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_on_relays([refusing.clone(), confirming.clone()]),
            )
            .unwrap();
        records.try_recv().unwrap();
        publications.stop(id);
        publications.stop(id);
        assert_eq!(stopped.try_recv().unwrap(), event_id);
        assert!(stopped.try_recv().is_err());
        assert!(records.try_recv().is_err());
        publications.answer(
            id,
            refusing,
            RelayAnswer::Refused {
                message: "late".into(),
            },
        );
        assert!(records.try_recv().is_err());
        publications.answer(
            id,
            confirming.clone(),
            RelayAnswer::Accepted {
                message: "stored".into(),
            },
        );
        assert_eq!(
            records.try_recv().unwrap().relays,
            BTreeSet::from([confirming])
        );
    }

    #[tokio::test]
    async fn a_publication_ends_when_every_target_answered_even_by_refusal() {
        let relays: Vec<_> = ["wss://first.example", "wss://second.example"]
            .into_iter()
            .map(|url| RelayUrl::parse(url).unwrap())
            .collect();
        let event = TestAccount::new("alice").note("delivery", 1).await;
        let publications = open(MemoryStore::default(), discarded()).unwrap();
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_exclusive_relays(relays.iter().cloned()),
            )
            .unwrap();

        for (index, relay) in relays.into_iter().enumerate() {
            publications.answer(
                id,
                relay,
                RelayAnswer::Refused {
                    message: "no".into(),
                },
            );
            let record = publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .clone();
            assert_eq!(record.is_terminal(), index == 1);
            assert_eq!(record.answers.len(), index + 1);
        }
    }

    #[tokio::test]
    async fn a_stopped_publication_is_terminal() {
        let event = TestAccount::new("alice").note("stop", 1).await;
        let publications = open(MemoryStore::default(), discarded()).unwrap();
        let id = publications
            .publish(Arc::new(event), Default::default())
            .unwrap();
        assert!(
            !publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .is_terminal()
        );

        publications.stop(id);

        assert!(
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .is_terminal()
        );
    }

    #[tokio::test]
    async fn retains_the_publishing_session_not_the_author_and_the_intended_relay() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        // Alice republishes Bob's event.
        let event = TestAccount::new("bob").note("hello", 1).await;
        let alice = TestAccount::new("alice");
        let publications = open(MemoryStore::default(), discarded()).unwrap();
        let scope = Scope::default()
            .with_session(alice.signer())
            .with_on_relays([relay.clone()]);

        let id = publications.publish(Arc::new(event), scope).unwrap();

        let publication = publications
            .publication(id)
            .unwrap()
            .snapshot()
            .record
            .clone();
        assert_eq!(publication.session, Some(alice.public_key()));
        assert_ne!(publication.session, Some(publication.event.pubkey));
        assert!(publication.targets.contains(&relay));
        assert!(publication.answers.is_empty());
    }

    #[tokio::test]
    async fn later_persistence_failure_does_not_stop_publication_progress() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event = TestAccount::new("alice").note("progress", 1).await;
        let publications = open(FailingUpdatesStore::default(), discarded()).unwrap();
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_on_relays([relay.clone()]),
            )
            .unwrap();

        publications.answer(
            id,
            relay.clone(),
            RelayAnswer::Refused {
                message: "blocked".into(),
            },
        );

        assert!(matches!(
            publications.publication(id).unwrap().snapshot().record.answers.get(&relay),
            Some(RelayAnswer::Refused { message }) if message == "blocked"
        ));
    }

    #[tokio::test]
    async fn serializes_updates_before_saving_the_durable_record() {
        let first_relay = RelayUrl::parse("wss://first.example").unwrap();
        let second_relay = RelayUrl::parse("wss://second.example").unwrap();
        let event = TestAccount::new("alice").note("save order", 1).await;
        let (second_update_started, second_update_seen) = std_mpsc::channel();
        let store = BlockingUpdateStore::new(second_update_started);
        let publications = open(store.clone(), discarded()).unwrap();
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default().with_on_relays([first_relay.clone(), second_relay.clone()]),
            )
            .unwrap();

        let first_publications = publications.clone();
        let first = std::thread::spawn(move || {
            first_publications.answer(
                id,
                first_relay,
                RelayAnswer::Refused {
                    message: "first".into(),
                },
            )
        });
        store.wait_for_first_update();

        let (second_call_started, second_call_seen) = std_mpsc::channel();
        let second_publications = publications.clone();
        let second = std::thread::spawn(move || {
            second_call_started.send(()).unwrap();
            second_publications.answer(
                id,
                second_relay,
                RelayAnswer::Refused {
                    message: "second".into(),
                },
            )
        });
        second_call_seen.recv().unwrap();
        let overlapping_save = second_update_seen.recv_timeout(Duration::from_millis(100));
        store.release_first_update();
        first.join().unwrap();
        second.join().unwrap();

        assert!(overlapping_save.is_err());
        let saved = store.load().unwrap();
        assert_eq!(saved.len(), 1);
        assert!(
            saved[0]
                .answers
                .contains_key(&RelayUrl::parse("wss://first.example").unwrap())
        );
        assert!(
            saved[0]
                .answers
                .contains_key(&RelayUrl::parse("wss://second.example").unwrap())
        );
    }

    #[tokio::test]
    async fn reopens_and_signs_fixed_event_with_the_signer_matching_its_author() {
        let alice = TestAccount::new("alice");
        let other = TestAccount::new("bob");
        let unsigned = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("saved")
            .finalize(alice.public_key())
            .unwrap();
        let signed = alice.sign(unsigned.clone()).await;
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = Scope::default()
            .with_session(alice.signer())
            .with_exclusive_relays([relay_url.clone()]);
        let store = MemoryStore::default();
        let saved = open(store.clone(), discarded()).unwrap();
        let id = saved.publish(Arc::new(unsigned), scope).unwrap();
        drop(saved);

        let transport = MockTransport::new();
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(sink(records)),
        )
        .build();
        let publications = open_with_delivery(
            store,
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();
        publications.bind_signer(other.signer());
        publications.bind_signer(alice.signer());

        let event = written_events(&transport, 1).await.remove(0).1;
        assert_eq!(event.id, signed.id);
        assert_eq!(event.pubkey, signed.pubkey);
        assert_eq!(event.created_at, signed.created_at);
        assert_eq!(event.kind, signed.kind);
        assert_eq!(event.tags, signed.tags);
        assert_eq!(event.content, signed.content);
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = publications
                    .publication(id)
                    .unwrap()
                    .snapshot()
                    .record
                    .clone();
                if publication.answers.contains_key(&relay_url) {
                    return publication;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(publication.event.sig.is_some());
        assert!(matches!(
            publication.answers.get(&relay_url),
            Some(RelayAnswer::Accepted { .. })
        ));
    }

    fn unsigned_by(author: PublicKey) -> Arc<Event> {
        Arc::new(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("needs a signer")
                .finalize(author)
                .unwrap(),
        )
    }

    fn scope_with(signer: Option<Arc<dyn Signer>>) -> Scope {
        let scope = Scope::default()
            .with_exclusive_relays([RelayUrl::parse("wss://scope.example").unwrap()]);
        match signer {
            Some(signer) => scope.with_session(signer),
            None => scope,
        }
    }

    #[tokio::test]
    async fn a_builder_is_finalized_as_the_scope_session_unless_it_names_an_author() {
        let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
        let store = MemoryStore::default();
        let publications = open(store.clone(), discarded()).unwrap();
        let note = || {
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("hello")
        };

        let id = publications
            .publish(note(), scope_with(Some(alice.signer())))
            .unwrap();
        let event = &publications
            .publication(id)
            .unwrap()
            .snapshot()
            .record
            .event;
        assert_eq!(event.pubkey, alice.public_key());
        assert_eq!(event.content, "hello");

        assert!(matches!(
            publications.publish(note(), scope_with(None)),
            Err(PublishError::NoSigner)
        ));
        assert!(matches!(
            publications.publish(
                note().pubkey(bob.public_key()),
                scope_with(Some(alice.signer()))
            ),
            Err(PublishError::SignerMismatch { author, .. }) if author == bob.public_key()
        ));
        assert!(matches!(
            publications.publish(EventBuilder::new(), scope_with(Some(alice.signer()))),
            Err(PublishError::Build(BuildError::MissingKind))
        ));
        assert_eq!(store.load().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn an_unsigned_event_without_a_scope_signer_is_refused_at_publish() {
        let alice = TestAccount::new("alice");
        let store = MemoryStore::default();
        let publications = open(store.clone(), discarded()).unwrap();

        let result = publications.publish(unsigned_by(alice.public_key()), scope_with(None));

        assert!(matches!(result, Err(PublishError::NoSigner)));
        assert!(store.load().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_unsigned_event_with_another_authors_signer_is_refused_at_publish() {
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let publications = open(MemoryStore::default(), discarded()).unwrap();

        let result = publications.publish(
            unsigned_by(alice.public_key()),
            scope_with(Some(bob.signer())),
        );

        assert!(matches!(
            result,
            Err(PublishError::SignerMismatch { signer, author })
                if signer == bob.public_key() && author == alice.public_key()
        ));
    }

    #[tokio::test]
    async fn a_restored_publication_without_its_authors_signer_waits_with_signer_unavailable() {
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let relay_url = RelayUrl::parse("wss://scope.example").unwrap();
        let store = MemoryStore::default();
        let saved = open(store.clone(), discarded()).unwrap();
        let id = saved
            .publish(
                unsigned_by(alice.public_key()),
                scope_with(Some(alice.signer())),
            )
            .unwrap();
        drop(saved);

        let relay = Relay::builder(
            relay_url,
            Arc::new(MockTransport::new()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            store.clone(),
            FavaRouting::new(),
            {
                let relay = relay.clone();
                move |_, _| relay.clone()
            },
            discarded(),
        )
        .unwrap();
        publications.bind_signer(bob.signer());
        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().signing_error.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        let unsigned = progress.snapshot();
        assert_eq!(
            unsigned.signing_error,
            Some(SignError::SignerUnavailable(alice.public_key()))
        );
        assert!(unsigned.record.event.sig.is_none());
        assert_eq!(store.load().unwrap()[0].event.sig, None);

        // Binding the author's signer signs it, and repeating the call is harmless.
        publications.bind_signer(alice.signer());
        publications.bind_signer(alice.signer());
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().record.event.sig.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(progress.snapshot().signing_error.is_none());
        publications.stop(id);
    }

    #[tokio::test]
    async fn a_signer_bound_while_the_delivery_task_is_ending_unsigned_still_signs() {
        let alice = TestAccount::new("alice");
        let relay_url = RelayUrl::parse("wss://scope.example").unwrap();
        let store = MemoryStore::default();
        let saved = open(store.clone(), discarded()).unwrap();
        let id = saved
            .publish(
                unsigned_by(alice.public_key()),
                scope_with(Some(alice.signer())),
            )
            .unwrap();
        drop(saved);
        let relay = Relay::builder(
            relay_url,
            Arc::new(MockTransport::new()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            store.clone(),
            FavaRouting::new(),
            {
                let relay = relay.clone();
                move |_, _| relay.clone()
            },
            discarded(),
        )
        .unwrap();
        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().signing_error.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        // Let the first task finish, then replay its last moments: it has looked up its signer
        // and found none (SignerUnavailable recorded) but is still registered as running.
        tokio::time::timeout(Duration::from_secs(1), async {
            while publications.inner.running.lock().unwrap().contains_key(&id) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        publications
            .inner
            .running
            .lock()
            .unwrap()
            .insert(id, CancellationToken::new());
        // The bind lands in the window: it records the signer, and its resume finds a runner.
        publications.bind_signer(alice.signer());
        assert!(progress.snapshot().record.event.sig.is_none());
        // The task then ends; it must pick the signer up rather than wait for another log in.
        publications.finish_delivery(id);
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().record.event.sig.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        publications.stop(id);
    }

    #[tokio::test]
    async fn a_publication_every_target_answered_is_not_delivered_again_after_reopen() {
        let alice = TestAccount::new("alice");
        let signed = alice.note("done", 1).await;
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = Scope::default().with_exclusive_relays([relay_url.clone()]);
        let store = MemoryStore::default();
        let saved = open(store.clone(), discarded()).unwrap();
        let id = saved.publish(Arc::new(signed), scope).unwrap();
        saved.answer(
            id,
            relay_url.clone(),
            RelayAnswer::Accepted {
                message: "stored".into(),
            },
        );
        drop(saved);

        let transport = MockTransport::new();
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(sink(records)),
        )
        .build();
        let publications = open_with_delivery(
            store,
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();

        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert_eq!(transport.relay(&relay_url).connects(), 0);
        assert!(
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .is_terminal()
        );
    }

    #[tokio::test]
    async fn routing_finishes_and_persists_before_an_unsigned_event_can_sign() {
        let alice = TestAccount::new("alice").public_key();
        let unsigned = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("route first")
            .finalize(alice)
            .unwrap();
        let relay = RelayUrl::parse("wss://route.example").unwrap();
        let routing = FavaRouting::new();
        let (records, _) = mpsc::unbounded_channel();
        let runtime = Relay::builder(
            relay.clone(),
            Arc::new(MockTransport::new()),
            relay_input(sink(records)),
        )
        .build();
        let first_runtime = runtime.clone();
        let publications = open_with_delivery(
            MemoryStore::default(),
            routing.clone(),
            move |_, _| first_runtime.clone(),
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                Arc::new(unsigned),
                Scope::default().with_session(Arc::new(PendingSigner(alice))),
            )
            .unwrap();

        let mut progress = publications.publication(id).unwrap();
        routing.install(Routers::new().with(StaticRelay(relay.clone())));
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = progress.snapshot().record.clone();
                if publication.routing_finished {
                    return publication;
                }
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(publication.targets.contains(&relay));
        assert!(publication.event.sig.is_none());

        let reopened_store = MemoryStore(Arc::new(Mutex::new(vec![publication])));
        let opens = Arc::new(AtomicUsize::new(0));
        let reopened_routing = FavaRouting::new();
        reopened_routing.install(Routers::new().with(CountingRouter(Arc::clone(&opens))));
        let _reopened = open_with_delivery(
            reopened_store,
            reopened_routing,
            move |_, _| runtime.clone(),
            discarded(),
        )
        .unwrap();
        tokio::task::yield_now().await;
        assert_eq!(opens.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn route_update_during_initial_application_survives_signing_and_answering() {
        let alice = TestAccount::new("alice");
        let unsigned = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("route race")
            .finalize(alice.public_key())
            .unwrap();
        let direct = RelayUrl::parse("wss://direct.example").unwrap();
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let final_relay = RelayUrl::parse("wss://final.example").unwrap();
        let destination = |relay: RelayUrl| Destination {
            relay,
            filters: Vec::new(),
            covers: BTreeSet::new(),
        };
        let initial = RouterObservation {
            destinations: vec![destination(first)],
            finished: false,
        };
        let final_state = RouterObservation {
            destinations: vec![destination(final_relay.clone())],
            finished: true,
        };
        let observation = Value::new(initial);
        let passes = Arc::new((Mutex::new(0), Condvar::new()));
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(RacingRouter {
            observation: observation.clone(),
            passes: Arc::clone(&passes),
        }));
        let store = RacingStore {
            records: Arc::default(),
            saves: Arc::new(AtomicUsize::new(0)),
            triggered: Arc::new(AtomicBool::new(false)),
            final_observation: observation,
            final_state,
            passes,
        };
        let transport = MockTransport::new();
        let (records, _) = mpsc::unbounded_channel();
        let runtime = Relay::builder(
            direct.clone(),
            Arc::new(transport.clone()),
            relay_input(sink(records)),
        )
        .build();
        let publications =
            open_with_delivery(store, routing, move |_, _| runtime.clone(), discarded()).unwrap();
        let id = publications
            .publish(
                Arc::new(unsigned),
                Scope::default()
                    .with_session(alice.signer())
                    .with_on_relays([direct.clone()]),
            )
            .unwrap();

        written_events(&transport, 1).await;
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = publications
                    .publication(id)
                    .unwrap()
                    .snapshot()
                    .record
                    .clone();
                if publication.routing_finished
                    && publication.targets.contains(&final_relay)
                    && publication.answers.contains_key(&direct)
                    && publication.event.sig.is_some()
                {
                    return publication;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(publication.targets.contains(&direct));
        assert!(matches!(
            publication.answers.get(&direct),
            Some(RelayAnswer::Accepted { .. })
        ));
    }

    #[tokio::test]
    async fn repeated_answers_and_stops_do_not_save_an_unchanged_record() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event = TestAccount::new("alice").note("already recorded", 1).await;
        let store = RecordingStore::default();
        let publications = FavaPublications::open(store.clone()).unwrap();
        let id = publications
            .publish(
                event,
                Scope::default().with_exclusive_relays([relay.clone()]),
            )
            .unwrap();

        let answer = RelayAnswer::Accepted {
            message: "accepted".into(),
        };
        publications.answer(id, relay.clone(), answer.clone());
        publications.answer(id, relay, answer);
        publications.stop(id);
        publications.stop(id);

        let saves = store.0.lock().unwrap();
        let stages: Vec<_> = saves
            .iter()
            .map(|record| (record.answers.len(), record.stopped))
            .collect();
        assert_eq!(stages, [(0, false), (1, false), (1, true)]);
    }

    #[tokio::test]
    async fn a_finished_route_saves_its_new_destinations_and_completion_together() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let transport = MockTransport::new();
        transport.silent(true);
        let runtime = Relay::builder(
            relay.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let routing = FavaRouting::new();
        routing.install(Routers::new().with(StaticRelay(relay.clone())));
        let store = RecordingStore::default();
        let publications = open_with_delivery(
            store.clone(),
            routing,
            move |_, _| runtime.clone(),
            discarded(),
        )
        .unwrap();
        let event = TestAccount::new("alice").note("routed", 1).await;
        publications.publish(event, Scope::default()).unwrap();

        written_events(&transport, 1).await;

        let saves = store.0.lock().unwrap();
        assert_eq!(saves.len(), 2, "one admission and one route update");
        assert!(saves[0].targets.is_empty());
        assert!(!saves[0].routing_finished);
        assert_eq!(saves[1].targets, BTreeSet::from([relay]));
        assert!(saves[1].routing_finished);
    }

    #[tokio::test]
    async fn offline_send_does_not_block_a_route_added_later() {
        let event = TestAccount::new("alice").note("two relays", 1).await;
        let offline = RelayUrl::parse("wss://offline.example").unwrap();
        let later = RelayUrl::parse("wss://later.example").unwrap();
        let routing = FavaRouting::new();
        let transport = MockTransport::new();
        // The first relay accepts the connection and never answers.
        transport.relay(&offline).silent(true);
        let relays = Arc::new(Mutex::new(BTreeMap::new()));
        let relays_for_delivery = Arc::clone(&relays);
        let transport_for_delivery = transport.clone();
        let publications = open_with_delivery(
            MemoryStore::default(),
            routing.clone(),
            move |url, _| {
                let mut relays = relays_for_delivery.lock().unwrap();
                relays
                    .entry(url.clone())
                    .or_insert_with(|| {
                        let (records, _) = mpsc::unbounded_channel();
                        Relay::builder(
                            url,
                            Arc::new(transport_for_delivery.clone()),
                            relay_input(sink(records)),
                        )
                        .build()
                    })
                    .clone()
            },
            discarded(),
        )
        .unwrap();
        publications
            .publish(
                Arc::new(event),
                Scope::default().with_on_relays([offline.clone()]),
            )
            .unwrap();

        let connects = |url: &RelayUrl| transport.relay(url).connects();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while connects(&offline) == 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();

        routing.install(Routers::new().with(StaticRelay(later.clone())));
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while connects(&later) == 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn gives_up_locally_after_twenty_attempts_and_keeps_late_relay_facts() {
        let event = TestAccount::new("alice").note("give up", 1).await;
        let accepted_relay = RelayUrl::parse("wss://accepted.example").unwrap();
        let unreachable_relay = RelayUrl::parse("wss://unreachable.example").unwrap();
        let transport = MockTransport::new();
        // The unreachable relay takes every connection and never answers.
        let unreachable = transport.relay(&unreachable_relay);
        unreachable.silent(true);
        let (records, _) = mpsc::unbounded_channel();
        let accepted_runtime = Relay::builder(
            accepted_relay.clone(),
            Arc::new(transport.clone()),
            relay_input(sink(records)),
        )
        .build();
        let (records, _) = mpsc::unbounded_channel();
        let unreachable_runtime = Relay::builder(
            unreachable_relay.clone(),
            Arc::new(transport.clone()),
            relay_input(sink(records)),
        )
        .build();
        let accepted_for_delivery = accepted_relay.clone();
        let unreachable_for_delivery = unreachable_runtime.clone();
        let store = MemoryStore::default();
        let latest_intended = Arc::new(Mutex::new(BTreeSet::new()));
        let latest_intended_cb = Arc::clone(&latest_intended);
        let publications = open(store.clone(), discarded()).unwrap();
        publications.on_intended_relays(Arc::new(move |_, relays| {
            *latest_intended_cb.lock().unwrap() = relays;
        }));
        let routing = FavaRouting::new();
        publications.start_delivery(routing.clone(), move |relay, _| {
            if relay == accepted_for_delivery {
                accepted_runtime.clone()
            } else {
                unreachable_for_delivery.clone()
            }
        });
        let id = publications
            .publish(
                Arc::new(event),
                Scope::default()
                    .with_on_relays([accepted_relay.clone(), unreachable_relay.clone()]),
            )
            .unwrap();

        let wait_for = |what: &'static str, mut done: Box<dyn FnMut() -> bool>| async move {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !done() {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            })
            .await
            .expect(what);
        };
        // Wait for the send itself to trigger connection attempt 1 before opening keep_connection.
        wait_for("first send attempt connected", {
            let unreachable = unreachable.clone();
            Box::new(move || unreachable.connects() == 1 && unreachable.held() == 1)
        })
        .await;
        let keep_connection = unreachable_runtime.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            Default::default(),
        );
        // Each attempt writes the REQ and the EVENT; the connection then ends.
        for attempt in 1..=20 {
            let held = unreachable.clone();
            let connected = unreachable.clone();
            wait_for(
                "an attempt reached the relay",
                Box::new(move || connected.connects() == attempt && held.held() == 2),
            )
            .await;
            if attempt < 20 {
                unreachable.disconnect();
            }
        }
        assert!(
            !publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .answers
                .contains_key(&unreachable_relay)
        );

        wait_for("the publication recorded give-up and became terminal", {
            let publications_for_wait = publications.clone();
            let accepted_relay = accepted_relay.clone();
            let unreachable_relay = unreachable_relay.clone();
            Box::new(move || {
                let record = &publications_for_wait
                    .publication(id)
                    .unwrap()
                    .snapshot()
                    .record;
                matches!(
                    record.answers.get(&accepted_relay),
                    Some(RelayAnswer::Accepted { .. })
                ) && record.gave_up.contains(&unreachable_relay)
            })
        })
        .await;
        let gave_up_record = publications
            .publication(id)
            .unwrap()
            .snapshot()
            .record
            .clone();
        assert!(!gave_up_record.answers.contains_key(&unreachable_relay));
        assert!(gave_up_record.unanswered_relays().next().is_none());
        // Before routing finishes, give-up settles the relay without making the publication terminal.
        assert!(!gave_up_record.routing_finished);
        assert!(!gave_up_record.is_terminal());
        let delivery = gave_up_record
            .deliveries()
            .into_iter()
            .find(|delivery| delivery.relay == unreachable_relay)
            .expect("unreachable relay listed in deliveries");
        assert_eq!(delivery.answer, None);
        assert!(delivery.gave_up);
        assert_eq!(delivery.status(), "gave up");
        assert!(
            !latest_intended.lock().unwrap().contains(&unreachable_relay),
            "gave-up relay must be cleared from intended-relay projections"
        );
        assert!(
            store.load().unwrap()[0]
                .gave_up
                .contains(&unreachable_relay)
        );

        // Once routing finishes, the publication transitions to terminal.
        routing.install(Routers::new());
        wait_for("routing finished and publication became terminal", {
            let publications_for_wait = publications.clone();
            Box::new(move || {
                publications_for_wait
                    .publication(id)
                    .unwrap()
                    .snapshot()
                    .record
                    .is_terminal()
            })
        })
        .await;
        assert!(store.load().unwrap()[0].is_terminal());

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            transport
                .events()
                .iter()
                .filter(|(relay, _)| relay == &accepted_relay)
                .count(),
            1,
            "an answered target is not sent to again"
        );
        assert_eq!(
            transport
                .events()
                .iter()
                .filter(|(relay, _)| relay == &unreachable_relay)
                .count(),
            20
        );

        // The twentieth connection answers late; the publication keeps the fact and clears gave_up.
        unreachable.answer_held().await;
        wait_for("the late answer was kept", {
            let publications_for_wait = publications.clone();
            let unreachable_relay = unreachable_relay.clone();
            Box::new(move || {
                matches!(
                    publications_for_wait
                        .publication(id)
                        .unwrap()
                        .snapshot()
                        .record
                        .answers
                        .get(&unreachable_relay),
                    Some(RelayAnswer::Accepted { .. })
                )
            })
        })
        .await;
        let final_record = publications
            .publication(id)
            .unwrap()
            .snapshot()
            .record
            .clone();
        assert!(!final_record.gave_up.contains(&unreachable_relay));
        let final_delivery = final_record
            .deliveries()
            .into_iter()
            .find(|delivery| delivery.relay == unreachable_relay)
            .unwrap();
        assert!(!final_delivery.gave_up);
        assert!(final_delivery.status().starts_with("accepted"));
        let stored = &store.load().unwrap()[0];
        assert!(matches!(
            stored.answers.get(&unreachable_relay),
            Some(RelayAnswer::Accepted { .. })
        ));
        assert!(!stored.gave_up.contains(&unreachable_relay));
        drop(keep_connection);
    }

    #[tokio::test]
    async fn stop_cancels_waiting_signing_without_freezing_late_answers() {
        let alice = TestAccount::new("alice");
        let unsigned = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("stop")
            .finalize(alice.public_key())
            .unwrap();
        let relay_url = RelayUrl::parse("wss://stop.example").unwrap();
        let transport = MockTransport::new();
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(sink(records)),
        )
        .build();
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                Arc::new(unsigned),
                Scope::default()
                    .with_session(Arc::new(PendingSigner(alice.public_key())))
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();
        publications.stop(id);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(transport.relay(&relay_url).connects(), 0);

        publications.answer(
            id,
            relay_url.clone(),
            RelayAnswer::Accepted {
                message: "late".into(),
            },
        );
        assert!(matches!(
            publications.publication(id).unwrap().snapshot().record.answers.get(&relay_url),
            Some(RelayAnswer::Accepted { message }) if message == "late"
        ));
    }

    #[tokio::test]
    async fn an_app_reads_each_relay_with_its_status_and_the_signature_state_as_text() {
        let author = TestAccount::new("alice");
        let signed = author.note("shown", 1).await;
        let waiting = Arc::new(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .finalize(author.public_key())
                .unwrap(),
        );
        let accepting = RelayUrl::parse("wss://accepts.example").unwrap();
        let refusing = RelayUrl::parse("wss://refuses.example").unwrap();
        let silent = RelayUrl::parse("wss://silent.example").unwrap();
        let publications = open(MemoryStore::default(), discarded()).unwrap();
        let id = publications
            .publish(
                Arc::new(signed.clone()),
                Scope::default().with_exclusive_relays([accepting.clone(), silent.clone()]),
            )
            .unwrap();
        publications.answer(
            id,
            accepting.clone(),
            RelayAnswer::Accepted {
                message: String::new(),
            },
        );
        publications.answer(
            id,
            refusing.clone(),
            RelayAnswer::Refused {
                message: "blocked: no".into(),
            },
        );
        let state = publications.publication(id).unwrap().snapshot();

        let rows: Vec<_> = state
            .record
            .deliveries()
            .into_iter()
            .map(|delivery| (delivery.relay.clone(), delivery.status()))
            .collect();
        assert_eq!(
            rows,
            [
                (accepting, "accepted".to_owned()),
                (refusing, "refused: blocked: no".to_owned()),
                (silent, "waiting".to_owned()),
            ]
        );
        assert_eq!(
            state.signature_state().to_string(),
            signed.sig.unwrap().to_hex()
        );

        let pending = PublicationState {
            record: PublicationRecord {
                event: waiting,
                ..state.record.clone()
            },
            signing_error: None,
        };
        assert_eq!(pending.signature_state(), SignatureState::Waiting);
        let declined = SignError::Signer(SignerError::new("declined by Alice"));
        let failed = PublicationState {
            signing_error: Some(declined.clone()),
            ..pending
        };
        assert_eq!(failed.signature_state().to_string(), declined.to_string());
    }

    #[tokio::test]
    async fn delivery_passes_publishing_session_not_event_author_to_relay_for() {
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let bob_event = bob.note("authored by bob", 1).await;
        assert_eq!(bob_event.pubkey, bob.public_key());
        assert_ne!(alice.public_key(), bob.public_key());

        let relay_url = RelayUrl::parse("wss://session.example").unwrap();
        let transport = MockTransport::new();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_for_delivery = Arc::clone(&seen);
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |url, account| {
                seen_for_delivery.lock().unwrap().push((url, account));
                relay.clone()
            },
            discarded(),
        )
        .unwrap();

        let id = publications
            .publish(
                Arc::new(bob_event),
                Scope::default()
                    .with_session(alice.signer())
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();

        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !progress.snapshot().record.answers.contains_key(&relay_url) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        assert_eq!(
            *seen.lock().unwrap(),
            vec![(relay_url, Some(alice.public_key()))]
        );
    }

    #[tokio::test]
    async fn delivery_passes_none_account_to_relay_for_when_scope_has_no_session() {
        let bob = TestAccount::new("bob");
        let bob_event = bob.note("anonymous republish", 1).await;

        let relay_url = RelayUrl::parse("wss://anonymous.example").unwrap();
        let transport = MockTransport::new();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_for_delivery = Arc::clone(&seen);
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |url, account| {
                seen_for_delivery.lock().unwrap().push((url, account));
                relay.clone()
            },
            discarded(),
        )
        .unwrap();

        let id = publications
            .publish(
                Arc::new(bob_event),
                Scope::default().with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();

        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !progress.snapshot().record.answers.contains_key(&relay_url) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        assert_eq!(*seen.lock().unwrap(), vec![(relay_url, None)]);
    }

    struct FnPolicy<F>(F);

    impl<F, Fut> fava_relay::AuthenticationPolicy for FnPolicy<F>
    where
        F: Fn(fava_relay::AuthenticationChallenge) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Option<fava_relay::AuthenticationDecision>>
            + Send
            + 'static,
    {
        fn decide(
            &self,
            challenge: fava_relay::AuthenticationChallenge,
        ) -> fava_relay::AuthenticationDecisionFuture {
            Box::pin((self.0)(challenge))
        }
    }

    #[tokio::test]
    async fn publish_authenticates_with_acting_session_signer_including_republish_of_presigned_event()
     {
        use fava_relay::{AuthenticationDecision, ClientMessage, RelayMessage};

        let alice = TestAccount::new("alice");
        let alice_pk = alice.public_key();
        let bob = TestAccount::new("bob");
        let bob_event = Arc::new(bob.note("authored by bob", 2).await);

        let relay_url = RelayUrl::parse("wss://auth-publish.example").unwrap();

        // Case 1: Alice publishes her own unsigned event under her session.
        // Case 2: Alice republishes Bob's pre-signed event under Alice's session.
        for (case, publishable, expected_author) in [
            (
                "own-unsigned",
                Publishable::Builder(
                    EventBuilder::new()
                        .kind(KIND_TEXT_NOTE)
                        .set_content("alice note"),
                ),
                alice_pk,
            ),
            (
                "republish-bob-presigned",
                Publishable::Event(Arc::clone(&bob_event)),
                bob.public_key(),
            ),
        ] {
            let transport = MockTransport::new();
            let mock = transport.relay(&relay_url);
            mock.stepped(true);

            let policy_signer: Arc<dyn Signer> = alice.signer();
            let policy: Arc<dyn fava_relay::AuthenticationPolicy> = Arc::new(FnPolicy(
                move |challenge: fava_relay::AuthenticationChallenge| {
                    let signer = Arc::clone(&policy_signer);
                    async move {
                        assert_eq!(challenge.account, Some(alice_pk), "case {case}");
                        Some(AuthenticationDecision::Authenticate { signer })
                    }
                },
            ));

            let relay = Relay::builder(
                relay_url.clone(),
                Arc::new(transport.clone()),
                relay_input(discarded()),
            )
            .auth_policies(vec![policy])
            .build();

            let publications = open_with_delivery(
                MemoryStore::default(),
                FavaRouting::new(),
                move |_, _| relay.clone(),
                discarded(),
            )
            .unwrap();

            let id = publications
                .publish(
                    publishable,
                    Scope::default()
                        .with_session(alice.signer())
                        .with_exclusive_relays([relay_url.clone()]),
                )
                .unwrap();

            mock.next_connect().await.accept();
            let ClientMessage::Event(first_event) = mock.next_write().await.finish() else {
                panic!("expected initial EVENT for {case}");
            };
            assert_eq!(first_event.pubkey, expected_author, "case {case}");

            mock.reply(RelayMessage::Ok {
                event_id: first_event.id,
                accepted: false,
                message: "auth-required: login to publish".into(),
            })
            .await;
            mock.reply(RelayMessage::Auth {
                challenge: format!("pub-{case}"),
            })
            .await;

            let ClientMessage::Auth(auth_event) = mock.next_write().await.finish() else {
                panic!("expected AUTH for {case}");
            };
            assert_eq!(auth_event.pubkey, alice_pk, "case {case}");
            assert!(auth_event.verify().is_ok(), "case {case}");

            mock.reply(RelayMessage::Ok {
                event_id: auth_event.id,
                accepted: true,
                message: String::new(),
            })
            .await;

            let ClientMessage::Event(retried_event) = mock.next_write().await.finish() else {
                panic!("expected rewritten EVENT after AUTH OK for {case}");
            };
            assert_eq!(retried_event.id, first_event.id, "case {case}");

            mock.reply(RelayMessage::Ok {
                event_id: retried_event.id,
                accepted: true,
                message: "stored".into(),
            })
            .await;

            let mut progress = publications.publication(id).unwrap();
            tokio::time::timeout(Duration::from_secs(1), async {
                while !progress.snapshot().record.answers.contains_key(&relay_url) {
                    progress.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            assert_eq!(
                progress.snapshot().record.answers.get(&relay_url),
                Some(&RelayAnswer::Accepted {
                    message: "stored".into()
                }),
                "case {case}"
            );
            mock.disconnect();
        }
    }

    #[tokio::test]
    async fn restored_presigned_publication_forwards_session_account_for_auth() {
        use fava_relay::{AuthenticationDecision, ClientMessage, RelayMessage};

        let alice = TestAccount::new("alice");
        let alice_pk = alice.public_key();
        let bob = TestAccount::new("bob");
        let bob_event = Arc::new(bob.note("restored presigned", 3).await);
        let relay_url = RelayUrl::parse("wss://restored-auth.example").unwrap();

        let store = MemoryStore::default();
        let initial = FavaPublications::open(store.clone()).unwrap();
        let id = initial
            .publish(
                bob_event.clone(),
                Scope::default()
                    .with_session(alice.signer())
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();
        drop(initial);

        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);

        let policy_signer: Arc<dyn Signer> = alice.signer();
        let policy: Arc<dyn fava_relay::AuthenticationPolicy> = Arc::new(FnPolicy(
            move |challenge: fava_relay::AuthenticationChallenge| {
                let signer = Arc::clone(&policy_signer);
                async move {
                    assert_eq!(challenge.account, Some(alice_pk));
                    Some(AuthenticationDecision::Authenticate { signer })
                }
            },
        ));

        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .auth_policies(vec![policy])
        .build();

        let reopened = open(store, discarded()).unwrap();
        // Calling bind_signer when only pre-signed records exist must retain zero signers.
        let ephemeral = TestAccount::new("ephemeral-presigned-bind").signer();
        let ephemeral_weak = Arc::downgrade(&ephemeral);
        reopened.bind_signer(ephemeral);
        assert_eq!(
            ephemeral_weak.strong_count(),
            0,
            "bind_signer must not retain a signer when no unsigned publications match"
        );
        // Restored pre-signed publications forward record.session to Relay::send without bind_signer.
        reopened.start_delivery(FavaRouting::new(), move |_, _| relay.clone());

        mock.next_connect().await.accept();
        let ClientMessage::Event(sent) = mock.next_write().await.finish() else {
            panic!("expected EVENT");
        };
        assert_eq!(sent.id, bob_event.id);

        mock.reply(RelayMessage::Ok {
            event_id: sent.id,
            accepted: false,
            message: "auth-required: login".into(),
        })
        .await;
        mock.reply(RelayMessage::Auth {
            challenge: "restored-c".into(),
        })
        .await;

        let ClientMessage::Auth(auth_event) = mock.next_write().await.finish() else {
            panic!("expected AUTH");
        };
        assert_eq!(auth_event.pubkey, alice_pk);

        mock.reply(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: String::new(),
        })
        .await;
        let ClientMessage::Event(retried) = mock.next_write().await.finish() else {
            panic!("expected retried EVENT");
        };
        assert_eq!(retried.id, bob_event.id);

        mock.reply(RelayMessage::Ok {
            event_id: retried.id,
            accepted: true,
            message: "ok".into(),
        })
        .await;

        let mut progress = reopened.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !progress.snapshot().record.answers.contains_key(&relay_url) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            progress.snapshot().record.answers.get(&relay_url),
            Some(&RelayAnswer::Accepted {
                message: "ok".into()
            })
        );
        mock.disconnect();
    }

    #[tokio::test]
    async fn publish_records_refused_when_auth_policy_declines_or_relay_rejects_auth() {
        use fava_relay::{AuthenticationDecision, ClientMessage, Decline, RelayMessage};

        let alice = TestAccount::new("alice");
        let relay_url = RelayUrl::parse("wss://auth-refused.example").unwrap();

        // Part A: Policy declines AUTH -> publication records RelayAnswer::Refused.
        {
            let transport = MockTransport::new();
            let mock = transport.relay(&relay_url);
            mock.stepped(true);

            let relay = Relay::builder(
                relay_url.clone(),
                Arc::new(transport.clone()),
                relay_input(discarded()),
            )
            .auth_policies(vec![
                Arc::new(Decline) as Arc<dyn fava_relay::AuthenticationPolicy>
            ])
            .build();

            let publications = open_with_delivery(
                MemoryStore::default(),
                FavaRouting::new(),
                move |_, _| relay.clone(),
                discarded(),
            )
            .unwrap();

            let id = publications
                .publish(
                    EventBuilder::new()
                        .kind(KIND_TEXT_NOTE)
                        .set_content("declined auth"),
                    Scope::default()
                        .with_session(alice.signer())
                        .with_exclusive_relays([relay_url.clone()]),
                )
                .unwrap();

            mock.next_connect().await.accept();
            let ClientMessage::Event(sent) = mock.next_write().await.finish() else {
                panic!("expected EVENT");
            };
            mock.reply(RelayMessage::Ok {
                event_id: sent.id,
                accepted: false,
                message: "auth-required: members only".into(),
            })
            .await;
            mock.reply(RelayMessage::Auth {
                challenge: "c-decline".into(),
            })
            .await;

            let mut progress = publications.publication(id).unwrap();
            tokio::time::timeout(Duration::from_secs(1), async {
                while !progress.snapshot().record.answers.contains_key(&relay_url) {
                    progress.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            assert_eq!(
                progress.snapshot().record.answers.get(&relay_url),
                Some(&RelayAnswer::Refused {
                    message: "auth-required: members only".into()
                })
            );
            mock.disconnect();
        }

        // Part B: Relay rejects AUTH with OK false -> publication records RelayAnswer::Refused.
        {
            let transport = MockTransport::new();
            let mock = transport.relay(&relay_url);
            mock.stepped(true);

            let policy_signer: Arc<dyn Signer> = alice.signer();
            let policy: Arc<dyn fava_relay::AuthenticationPolicy> = Arc::new(FnPolicy(
                move |_challenge: fava_relay::AuthenticationChallenge| {
                    let signer = Arc::clone(&policy_signer);
                    async move { Some(AuthenticationDecision::Authenticate { signer }) }
                },
            ));

            let relay = Relay::builder(
                relay_url.clone(),
                Arc::new(transport.clone()),
                relay_input(discarded()),
            )
            .auth_policies(vec![policy])
            .build();

            let publications = open_with_delivery(
                MemoryStore::default(),
                FavaRouting::new(),
                move |_, _| relay.clone(),
                discarded(),
            )
            .unwrap();

            let id = publications
                .publish(
                    EventBuilder::new()
                        .kind(KIND_TEXT_NOTE)
                        .set_content("rejected auth"),
                    Scope::default()
                        .with_session(alice.signer())
                        .with_exclusive_relays([relay_url.clone()]),
                )
                .unwrap();

            mock.next_connect().await.accept();
            let ClientMessage::Event(sent) = mock.next_write().await.finish() else {
                panic!("expected EVENT");
            };
            mock.reply(RelayMessage::Ok {
                event_id: sent.id,
                accepted: false,
                message: "auth-required: members only".into(),
            })
            .await;
            mock.reply(RelayMessage::Auth {
                challenge: "c-reject".into(),
            })
            .await;

            let ClientMessage::Auth(auth_event) = mock.next_write().await.finish() else {
                panic!("expected AUTH");
            };
            mock.reply(RelayMessage::Ok {
                event_id: auth_event.id,
                accepted: false,
                message: "restricted: unknown pubkey".into(),
            })
            .await;

            let mut progress = publications.publication(id).unwrap();
            tokio::time::timeout(Duration::from_secs(1), async {
                while !progress.snapshot().record.answers.contains_key(&relay_url) {
                    progress.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            assert_eq!(
                progress.snapshot().record.answers.get(&relay_url),
                Some(&RelayAnswer::Refused {
                    message: "restricted: unknown pubkey".into()
                })
            );
            mock.disconnect();
        }
    }

    #[tokio::test]
    async fn publications_lists_empty_in_session_and_restored_intents() {
        let store = MemoryStore::default();
        let publications = open(store.clone(), discarded()).unwrap();
        assert!(publications.publications().is_empty());

        let alice = TestAccount::new("alice");
        let relay = RelayUrl::parse("wss://enum.example").unwrap();
        let first_event = Arc::new(alice.note("first", 1).await);
        let second_event = Arc::new(alice.note("second", 2).await);
        let first_id = publications
            .publish(
                first_event,
                Scope::default().with_exclusive_relays([relay.clone()]),
            )
            .unwrap();
        let second_id = publications
            .publish(
                second_event,
                Scope::default().with_exclusive_relays([relay.clone()]),
            )
            .unwrap();

        let listed = publications.publications();
        let listed_ids: Vec<_> = listed
            .iter()
            .map(|live| live.snapshot().record.id)
            .collect();
        let mut expected = vec![first_id, second_id];
        expected.sort();
        assert_eq!(listed_ids, expected);

        // Returned handles are live and observe subsequent transitions.
        let first_live = listed
            .into_iter()
            .find(|live| live.snapshot().record.id == first_id)
            .unwrap();
        publications.answer(
            first_id,
            relay.clone(),
            RelayAnswer::Accepted {
                message: "ok".into(),
            },
        );
        assert!(first_live.snapshot().record.answers.contains_key(&relay));
        let _ = first_live.capture();

        drop(publications);

        let reopened = open(store, discarded()).unwrap();
        let restored_ids: Vec<_> = reopened
            .publications()
            .into_iter()
            .map(|live| live.snapshot().record.id)
            .collect();
        assert_eq!(restored_ids, expected);
    }

    #[tokio::test]
    async fn panicking_delivery_clears_running_and_signers_without_respawning() {
        struct PanickingSigner {
            pubkey: PublicKey,
            calls: Arc<AtomicUsize>,
        }
        impl Signer for PanickingSigner {
            fn public_key(&self) -> PublicKey {
                self.pubkey
            }
            fn signature(&self, _: &Event) -> fava_signer::SignerFuture<Signature> {
                let calls = Arc::clone(&self.calls);
                Box::pin(async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    panic!("simulated signer panic");
                })
            }
        }

        let alice = TestAccount::new("alice");
        let calls = Arc::new(AtomicUsize::new(0));
        let relay_url = RelayUrl::parse("wss://panic.example").unwrap();
        let transport = MockTransport::new();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();

        let id = publications
            .publish(
                unsigned_by(alice.public_key()),
                Scope::default()
                    .with_session(Arc::new(PanickingSigner {
                        pubkey: alice.public_key(),
                        calls: Arc::clone(&calls),
                    }))
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();

        tokio::time::timeout(Duration::from_secs(1), async {
            while publications.inner.running.lock().unwrap().contains_key(&id) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        // Give any accidental respawn a chance to fire; there must be none.
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(!publications.inner.running.lock().unwrap().contains_key(&id));
        assert!(!publications.inner.signers.lock().unwrap().contains_key(&id));
        assert!(
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .event
                .sig
                .is_none()
        );

        // Once a working signer is bound, recovery proceeds cleanly.
        publications.bind_signer(alice.signer());
        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !progress.snapshot().record.answers.contains_key(&relay_url) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(progress.snapshot().record.event.sig.is_some());
        assert!(progress.snapshot().record.is_terminal());
    }

    #[test]
    fn drop_outside_tokio_runtime_does_not_panic() {
        let publications = FavaPublications::open(MemoryStore::default()).unwrap();
        drop(publications);
    }

    #[tokio::test]
    async fn explicit_stop_cancels_only_the_stopped_publication() {
        let alice = TestAccount::new("alice");
        let relay_a = RelayUrl::parse("wss://stop-a.example").unwrap();
        let relay_b = RelayUrl::parse("wss://stop-b.example").unwrap();
        let transport = MockTransport::new();
        transport.relay(&relay_a).silent(true);
        let runtime_a = Relay::builder(
            relay_a.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let runtime_b = Relay::builder(
            relay_b.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let relay_a_match = relay_a.clone();
        let publications = open(MemoryStore::default(), discarded()).unwrap();
        let (stops_tx, mut stops_rx) = mpsc::unbounded_channel();
        publications.on_stop(Arc::new(move |id| {
            let _ = stops_tx.send(id);
        }));
        publications.start_delivery(FavaRouting::new(), move |url, _| {
            if url == relay_a_match {
                runtime_a.clone()
            } else {
                runtime_b.clone()
            }
        });

        let event_a = Arc::new(alice.note("stop me", 1).await);
        let event_b = Arc::new(alice.note("keep going", 2).await);
        let id_a = publications
            .publish(
                Arc::clone(&event_a),
                Scope::default().with_exclusive_relays([relay_a.clone()]),
            )
            .unwrap();
        let id_b = publications
            .publish(
                Arc::clone(&event_b),
                Scope::default().with_exclusive_relays([relay_b.clone()]),
            )
            .unwrap();

        publications.stop(id_a);
        assert_eq!(stops_rx.try_recv().unwrap(), event_a.id);

        let mut progress_b = publications.publication(id_b).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !progress_b.snapshot().record.answers.contains_key(&relay_b) {
                progress_b.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(!progress_b.snapshot().record.stopped);
        assert!(progress_b.snapshot().record.is_terminal());
        assert!(stops_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn drop_tears_down_parked_delivery_tasks_without_altering_durable_state() {
        struct TrackedPendingSigner {
            pubkey: PublicKey,
            token: Arc<()>,
        }
        impl Signer for TrackedPendingSigner {
            fn public_key(&self) -> PublicKey {
                self.pubkey
            }
            fn signature(&self, _: &Event) -> fava_signer::SignerFuture<Signature> {
                let _held = Arc::clone(&self.token);
                Box::pin(async move {
                    let _keep = _held;
                    std::future::pending().await
                })
            }
        }

        struct TrackedUnfinishedRouter {
            token: Arc<()>,
            observation: Value<RouterObservation>,
        }
        struct TrackedUnfinishedWork {
            _token: Arc<()>,
            observation: Value<RouterObservation>,
        }
        impl Router for TrackedUnfinishedRouter {
            fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
                Box::new(TrackedUnfinishedWork {
                    _token: Arc::clone(&self.token),
                    observation: self.observation.clone(),
                })
            }
        }
        impl RouterWork for TrackedUnfinishedWork {
            fn routes(&self, _: &[Destination]) -> RouterObservation {
                self.observation.snapshot().as_ref().clone()
            }
            fn changes(&self) -> Option<Changes> {
                Some(self.observation.live().changes())
            }
        }

        let alice = TestAccount::new("alice");
        let silent_relay = RelayUrl::parse("wss://drop-silent.example").unwrap();
        let accepted_relay = RelayUrl::parse("wss://drop-accepted.example").unwrap();
        let gave_up_relay = RelayUrl::parse("wss://drop-gave-up.example").unwrap();
        let transport = MockTransport::new();
        transport.relay(&silent_relay).silent(true);
        let gave_up_mock = transport.relay(&gave_up_relay);
        gave_up_mock.silent(true);

        let silent_runtime = Relay::builder(
            silent_relay.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let accepted_runtime = Relay::builder(
            accepted_relay.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let gave_up_runtime = Relay::builder(
            gave_up_relay.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let gave_up_keep_runtime = gave_up_runtime.clone();

        let signer_token = Arc::new(());
        let signer_weak = Arc::downgrade(&signer_token);
        let router_token = Arc::new(());
        let router_weak = Arc::downgrade(&router_token);

        let routing = FavaRouting::new();
        routing.install(Routers::new().with(TrackedUnfinishedRouter {
            token: router_token,
            observation: Value::new(RouterObservation {
                destinations: Vec::new(),
                finished: false,
            }),
        }));

        let store = MemoryStore::default();
        let stops = Arc::new(AtomicUsize::new(0));
        let stops_cb = Arc::clone(&stops);
        let publications = open(store.clone(), discarded()).unwrap();
        publications.on_stop(Arc::new(move |_| {
            stops_cb.fetch_add(1, Ordering::SeqCst);
        }));
        let inner_weak = Arc::downgrade(&publications.inner);

        let silent_match = silent_relay.clone();
        let accepted_match = accepted_relay.clone();
        publications.start_delivery(routing, move |url, _| {
            if url == silent_match {
                silent_runtime.clone()
            } else if url == accepted_match {
                accepted_runtime.clone()
            } else {
                gave_up_runtime.clone()
            }
        });

        // (a) Parked retrying an unreachable/silent relay.
        let id_retrying = publications
            .publish(
                Arc::new(alice.note("retrying", 1).await),
                Scope::default().with_exclusive_relays([silent_relay.clone()]),
            )
            .unwrap();
        // (b) Parked waiting on a PendingSigner.
        let id_signing = publications
            .publish(
                unsigned_by(alice.public_key()),
                Scope::default()
                    .with_session(Arc::new(TrackedPendingSigner {
                        pubkey: alice.public_key(),
                        token: signer_token,
                    }))
                    .with_exclusive_relays([accepted_relay.clone()]),
            )
            .unwrap();
        // (c) Parked waiting on an unfinished Route.
        let id_routing = publications
            .publish(Arc::new(alice.note("routing", 2).await), Scope::default())
            .unwrap();
        // (d) Parked waiting on a late SendReply after 20-attempt give-up.
        let id_late_reply = publications
            .publish(
                Arc::new(alice.note("late-reply", 3).await),
                Scope::default()
                    .with_exclusive_relays([accepted_relay.clone(), gave_up_relay.clone()]),
            )
            .unwrap();

        // Wait for (a) to connect, and drive (d) through 20 attempts into open-reply wait.
        tokio::time::timeout(Duration::from_secs(2), async {
            while transport.relay(&silent_relay).connects() == 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while gave_up_mock.connects() < 1 || gave_up_mock.held() < 1 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        let keep_gave_up_conn = gave_up_keep_runtime.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            Default::default(),
        );
        for attempt in 1..=20 {
            tokio::time::timeout(Duration::from_secs(10), async {
                while gave_up_mock.connects() < attempt || gave_up_mock.held() < 2 {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            })
            .await
            .unwrap();
            if attempt < 20 {
                gave_up_mock.disconnect();
            }
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while !publications
                .publication(id_late_reply)
                .unwrap()
                .snapshot()
                .record
                .gave_up
                .contains(&gave_up_relay)
            {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();

        // Hold an external Live handle across drop: it must not retain Inner and must close.
        let mut live_retrying = publications.publication(id_retrying).unwrap();
        let saved_before_drop = store.load().unwrap();

        // Drop the last FavaPublications handle: every detached delivery task must tear down.
        drop(publications);

        assert_eq!(inner_weak.strong_count(), 0, "Inner must drop immediately");
        assert!(
            live_retrying.changed().await.is_err(),
            "held Live handle should observe closure after drop"
        );
        tokio::time::timeout(Duration::from_secs(2), async {
            while signer_weak.strong_count() > 0 || router_weak.strong_count() > 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();

        // Drop must NOT stop persisted records, modify the store, or invoke on_stop.
        assert_eq!(stops.load(Ordering::SeqCst), 0);
        let saved_after_drop = store.load().unwrap();
        assert_eq!(saved_after_drop, saved_before_drop);
        for id in [id_retrying, id_signing, id_routing] {
            let record = saved_after_drop
                .iter()
                .find(|record| record.id == id)
                .expect("unfinished record preserved");
            assert!(!record.stopped);
        }

        // Reopening against the same store resumes unfinished publications and delivers them.
        let transport2 = MockTransport::new();
        let reopened = open_with_delivery(
            store,
            FavaRouting::new(),
            {
                let transport2 = transport2.clone();
                move |url, _| {
                    Relay::builder(url, Arc::new(transport2.clone()), relay_input(discarded()))
                        .build()
                }
            },
            discarded(),
        )
        .unwrap();
        reopened.bind_signer(alice.signer());
        for id in [id_retrying, id_signing] {
            let mut progress = reopened.publication(id).unwrap();
            tokio::time::timeout(Duration::from_secs(2), async {
                while !progress.snapshot().record.is_terminal() {
                    progress.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            assert!(!progress.snapshot().record.stopped);
        }
        drop(keep_gave_up_conn);
    }

    #[tokio::test]
    async fn ephemeral_signer_drops_immediately_after_signing_while_relay_delivery_pending() {
        use fava_relay::{ClientMessage, RelayMessage};

        let relay_url = RelayUrl::parse("wss://ephemeral-drop.example").unwrap();
        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();

        let ephemeral = TestAccount::new("ephemeral-unsigned").signer();
        let weak = Arc::downgrade(&ephemeral);
        let id = publications
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("drop signer after signing"),
                Scope::default()
                    .with_session(ephemeral)
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();

        // Wait until the publication is signed; relay has not even accepted the connection yet.
        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while progress.snapshot().record.event.sig.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        assert_eq!(
            weak.strong_count(),
            0,
            "ephemeral signer must be dropped immediately once signed, before relay delivery completes"
        );
        assert!(progress.snapshot().record.answers.is_empty());

        // Relay delivery still completes cleanly after the signer is gone.
        mock.next_connect().await.accept();
        let ClientMessage::Event(sent) = mock.next_write().await.finish() else {
            panic!("expected EVENT");
        };
        assert!(sent.sig.is_some());
        mock.reply(RelayMessage::Ok {
            event_id: sent.id,
            accepted: true,
            message: "stored".into(),
        })
        .await;
        tokio::time::timeout(Duration::from_secs(1), async {
            while !progress.snapshot().record.answers.contains_key(&relay_url) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            progress.snapshot().record.answers.get(&relay_url),
            Some(&RelayAnswer::Accepted {
                message: "stored".into()
            })
        );
        mock.disconnect();
    }

    #[tokio::test]
    async fn presigned_publish_and_stop_drop_ephemeral_signer_immediately() {
        let relay_url = RelayUrl::parse("wss://ephemeral-presigned-stop.example").unwrap();
        let publications = open(MemoryStore::default(), discarded()).unwrap();

        // 1. Pre-signed publish with ephemeral session drops signer immediately on publish() return.
        let bob = TestAccount::new("bob-presigned-author");
        let presigned = Arc::new(bob.note("already signed", 10).await);
        let ephemeral_presigned = TestAccount::new("ephemeral-republisher").signer();
        let weak_presigned = Arc::downgrade(&ephemeral_presigned);
        let _presigned_id = publications
            .publish(
                presigned,
                Scope::default()
                    .with_session(ephemeral_presigned)
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();
        assert_eq!(
            weak_presigned.strong_count(),
            0,
            "pre-signed publish must never retain the scope signer"
        );

        // 2. Unsigned publish without start_delivery() drops signer immediately on stop(id).
        let ephemeral_unstarted = TestAccount::new("ephemeral-unstarted-stop").signer();
        let weak_unstarted = Arc::downgrade(&ephemeral_unstarted);
        let unstarted_id = publications
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("stopped before delivery"),
                Scope::default()
                    .with_session(ephemeral_unstarted)
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();
        assert_eq!(weak_unstarted.strong_count(), 1);
        publications.stop(unstarted_id);
        assert_eq!(
            weak_unstarted.strong_count(),
            0,
            "stop(id) without start_delivery() must release the held signer immediately"
        );

        // 3. Unsigned publish with deferred async signer under start_delivery() drops signer on stop(id).
        let transport = MockTransport::new();
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let active = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();
        let (pending_signer, mut pending_requests) =
            DeferredTestSigner::new("ephemeral-inflight-stop");
        let weak_pending = Arc::downgrade(&pending_signer);
        let inflight_id = active
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("stopped mid signing"),
                Scope::default()
                    .with_session(pending_signer)
                    .with_exclusive_relays([relay_url]),
            )
            .unwrap();
        let (_event, _reply) = pending_requests.recv().await.expect("signing started");
        active.stop(inflight_id);
        tokio::time::timeout(Duration::from_secs(1), async {
            while weak_pending.strong_count() > 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }

    struct DeferredTestSigner {
        pubkey: PublicKey,
        requests: tokio::sync::mpsc::UnboundedSender<(
            Event,
            tokio::sync::oneshot::Sender<Result<Signature, SignerError>>,
        )>,
    }

    impl DeferredTestSigner {
        #[allow(clippy::type_complexity)]
        fn new(
            name: &str,
        ) -> (
            Arc<Self>,
            tokio::sync::mpsc::UnboundedReceiver<(
                Event,
                tokio::sync::oneshot::Sender<Result<Signature, SignerError>>,
            )>,
        ) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let signer = Arc::new(Self {
                pubkey: TestAccount::new(name).public_key(),
                requests: tx,
            });
            (signer, rx)
        }
    }

    impl Signer for DeferredTestSigner {
        fn public_key(&self) -> PublicKey {
            self.pubkey
        }

        fn signature(&self, event: &Event) -> fava_signer::SignerFuture<Signature> {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let _ = self.requests.send((event.clone(), tx));
            Box::pin(async move {
                match rx.await {
                    Ok(result) => result,
                    Err(_) => Err(SignerError::new("deferred test signer closed")),
                }
            })
        }
    }

    #[tokio::test]
    async fn signing_error_and_concurrent_bind_signer_release_ephemeral_signer_cleanly() {
        let relay_url = RelayUrl::parse("wss://ephemeral-err-race.example").unwrap();
        let transport = MockTransport::new();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);
        let relay = Relay::builder(
            relay_url.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();

        // 1. SignError::Signer drops signer immediately.
        let (refusing_signer, mut refusing_requests) =
            DeferredTestSigner::new("ephemeral-refusing");
        let weak_refusing = Arc::downgrade(&refusing_signer);
        let err_id = publications
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("refused signing"),
                Scope::default()
                    .with_session(refusing_signer)
                    .with_exclusive_relays([relay_url.clone()]),
            )
            .unwrap();
        let (_event, reply) = refusing_requests.recv().await.unwrap();
        let _ = reply.send(Err(SignerError::new("user rejected")));
        let mut err_progress = publications.publication(err_id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(
                err_progress.snapshot().signing_error,
                Some(SignError::Signer(_))
            ) {
                err_progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            weak_refusing.strong_count(),
            0,
            "SignError::Signer must drop the signer immediately"
        );

        // 2. Concurrent bind_signer while signing is in flight must neither double-bind nor leak.
        let (inflight_signer, mut inflight_requests) = DeferredTestSigner::new("ephemeral-race");
        let author_account = TestAccount::new("ephemeral-race");
        let weak_inflight = Arc::downgrade(&inflight_signer);
        let race_id = publications
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("concurrent bind"),
                Scope::default()
                    .with_session(inflight_signer)
                    .with_exclusive_relays([relay_url]),
            )
            .unwrap();
        let (event_to_sign, reply) = inflight_requests.recv().await.unwrap();

        // Calling bind_signer with another signer for the same author while signing is in flight
        // must see Entry::Occupied and retain zero references to the second signer.
        let duplicate_signer = TestAccount::new("ephemeral-race").signer();
        let weak_duplicate = Arc::downgrade(&duplicate_signer);
        publications.bind_signer(duplicate_signer);
        assert_eq!(
            weak_duplicate.strong_count(),
            0,
            "bind_signer must not bind over an in-flight signer"
        );

        let sig = author_account
            .signer()
            .signature(&event_to_sign)
            .await
            .unwrap();
        let _ = reply.send(Ok(sig));
        let mut race_progress = publications.publication(race_id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while race_progress.snapshot().record.event.sig.is_none() {
                race_progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            weak_inflight.strong_count(),
            0,
            "in-flight signer must drop immediately after signing completes"
        );

        // Calling bind_signer again after signing completed must also retain zero references.
        let post_sign_signer = TestAccount::new("ephemeral-race").signer();
        let weak_post_sign = Arc::downgrade(&post_sign_signer);
        publications.bind_signer(post_sign_signer);
        assert_eq!(
            weak_post_sign.strong_count(),
            0,
            "bind_signer must not bind an already-signed publication"
        );
    }

    #[tokio::test]
    async fn automatic_relay_acceptance_emits_once_from_relay_before_withdrawing_intention() {
        let relay = RelayUrl::parse("wss://once.example").unwrap();
        let transport = MockTransport::new();
        let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        let relay_log = Arc::clone(&log);
        let relay_runtime = Relay::builder(
            relay.clone(),
            Arc::new(transport),
            relay_input(Arc::new(move |record| {
                relay_log
                    .lock()
                    .unwrap()
                    .push(format!("relay:{:?}", record.relays));
            })),
        )
        .build();

        let pub_event_log = Arc::clone(&log);
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay_runtime.clone(),
            Arc::new(move |record| {
                pub_event_log
                    .lock()
                    .unwrap()
                    .push(format!("pub_event:{:?}", record.relays));
            }),
        )
        .unwrap();
        let intended_log = Arc::clone(&log);
        publications.on_intended_relays(Arc::new(move |_, relays| {
            intended_log
                .lock()
                .unwrap()
                .push(format!("intended:{relays:?}"));
        }));

        let event = TestAccount::new("alice").note("single handoff", 1).await;
        let id = publications
            .publish(
                event,
                Scope::default().with_exclusive_relays([relay.clone()]),
            )
            .unwrap();

        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while !progress.snapshot().record.answers.contains_key(&relay) {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        let entries = log.lock().unwrap().clone();
        let relay_pos = entries
            .iter()
            .position(|entry| entry.starts_with("relay:"))
            .expect("relay must emit confirmed acceptance");
        let withdraw_pos = entries
            .iter()
            .position(|entry| entry == "intended:{}")
            .expect("publications must withdraw intention after acceptance");
        assert!(
            relay_pos < withdraw_pos,
            "confirmed relay emission must precede intention withdrawal: {entries:?}"
        );
        assert_eq!(
            entries.iter().filter(|e| e.starts_with("relay:")).count(),
            1,
            "relay must emit acceptance exactly once: {entries:?}"
        );
        assert_eq!(
            entries
                .iter()
                .filter(|e| e.starts_with("pub_event:"))
                .count(),
            1,
            "publications must only emit initial publish, not a duplicate acceptance: {entries:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn manual_acceptance_wakes_retry_loop_through_durable_receipt() {
        let unreachable_relay = RelayUrl::parse("wss://unreachable.example").unwrap();
        let manual = RelayUrl::parse("wss://manual.example").unwrap();
        let transport = MockTransport::new();
        let unreachable = transport.relay(&unreachable_relay);
        unreachable.silent(true);

        let relay_runtime = Relay::builder(
            unreachable_relay.clone(),
            Arc::new(transport.clone()),
            relay_input(discarded()),
        )
        .build();
        let publications = open_with_delivery(
            MemoryStore::default(),
            FavaRouting::new(),
            move |_, _| relay_runtime.clone(),
            discarded(),
        )
        .unwrap();

        let event = TestAccount::new("alice").note("manual wake", 1).await;
        let id = publications
            .publish(
                event,
                Scope::default().with_exclusive_relays([unreachable_relay.clone()]),
            )
            .unwrap();

        // Drive 20 send attempts while no relay has accepted yet.
        for expected in 1..=20 {
            for _ in 0..20 {
                if unreachable.connects() >= expected && unreachable.held() >= expected {
                    break;
                }
                tokio::time::advance(Duration::from_secs(60)).await;
                tokio::task::yield_now().await;
            }
            if expected < 20 {
                unreachable.disconnect();
            }
        }
        assert!(unreachable.connects() >= 20);
        assert!(
            !publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .gave_up
                .contains(&unreachable_relay),
            "must not give up before another relay accepts"
        );

        // A manual acceptance updates the durable receipt and wakes the retry loop to give up.
        publications.answer(
            id,
            manual,
            RelayAnswer::Accepted {
                message: "manual ok".into(),
            },
        );
        let mut progress = publications.publication(id).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !progress
                .snapshot()
                .record
                .gave_up
                .contains(&unreachable_relay)
            {
                progress.changed().await.unwrap();
            }
        })
        .await
        .expect("manual acceptance must wake retry loop to give up after 20 attempts");
    }
}
