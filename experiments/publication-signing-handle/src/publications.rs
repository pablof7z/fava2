use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, watch};

use crate::{
    accounts::{Accounts, SigningCompletion, SigningResult, Signer},
    events::{AcceptResult, Events},
    types::{Event, EventBuilder, PublicKey, PublicationId, WriteRelays},
};

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct StoredPublication {
    pub pub_id: PublicationId,
    pub state_label: &'static str,
}

#[derive(Debug)]
pub struct StoreError(pub String);

pub struct TestStore {
    records: Mutex<HashMap<PublicationId, StoredPublication>>,
    should_fail: Mutex<bool>,
}

impl TestStore {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            records: Mutex::new(HashMap::new()),
            should_fail: Mutex::new(false),
        })
    }

    pub fn trigger_failure(&self) {
        *self.should_fail.lock().unwrap() = true;
    }

    pub fn write(&self, record: StoredPublication) -> Result<(), StoreError> {
        if *self.should_fail.lock().unwrap() {
            return Err(StoreError(format!(
                "store failure triggered for {}",
                record.pub_id
            )));
        }
        self.records.lock().unwrap().insert(record.pub_id, record);
        Ok(())
    }

    pub fn get(&self, id: &PublicationId) -> Option<StoredPublication> {
        self.records.lock().unwrap().get(id).cloned()
    }
}

// ---------------------------------------------------------------------------
// State types
// ---------------------------------------------------------------------------

/// All materialization phases owned by Publications.
#[derive(Debug, Clone, PartialEq)]
pub enum MaterializationState {
    /// Waiting for a signer to be attached for this event's author.
    AwaitingSignature,
    /// A sign request has been dispatched; waiting for the completion.
    Signing,
    /// Signing succeeded; waiting for Events to accept the candidate.
    AwaitingEventsAcceptance { candidate_id: crate::types::EventId },
    /// Events accepted the event.
    AcceptedByEvents { event_id: crate::types::EventId },
    /// The signer refused to sign.
    SigningRefused(String),
    /// Events refused the event.
    EventRefused,
    /// The call to Events.accept() failed unexpectedly.
    EventAcceptanceFailed,
}

/// The full observable state of a single publication.
#[derive(Debug, Clone)]
pub struct PublicationState {
    pub id: PublicationId,
    pub write_relays: WriteRelays,
    pub materialization: MaterializationState,
    /// True when Publications has encountered a store failure. All handles
    /// receive one final notification with this flag set; channels remain open
    /// (no RecvError) but the state is frozen.
    pub instance_failed: bool,
}

// ---------------------------------------------------------------------------
// Internal record
// ---------------------------------------------------------------------------

struct PubRecord {
    pub_id: PublicationId,
    /// Present for unsigned publications; absent for publish_signed.
    builder: Option<EventBuilder>,
    /// The event author (needed to look up the signer).
    author: PublicKey,
    write_relays: WriteRelays,
    state: MaterializationState,
    /// Incremented each time we enter the Signing phase, so stale completions
    /// from a prior signing attempt are rejected.
    generation: u64,
    state_tx: watch::Sender<PublicationState>,
}

impl PubRecord {
    fn current_pub_state(&self, instance_failed: bool) -> PublicationState {
        PublicationState {
            id: self.pub_id,
            write_relays: self.write_relays.clone(),
            materialization: self.state.clone(),
            instance_failed,
        }
    }

    fn broadcast(&self, instance_failed: bool) {
        let _ = self.state_tx.send(self.current_pub_state(instance_failed));
    }
}

// ---------------------------------------------------------------------------
// Inner shared state
// ---------------------------------------------------------------------------

struct Inner {
    records: HashMap<PublicationId, PubRecord>,
    instance_failed: bool,
    level_version: u64,
    level_tx: watch::Sender<u64>,
}

impl Inner {
    fn fail_all(&mut self) {
        self.instance_failed = true;
        for record in self.records.values() {
            record.broadcast(true);
        }
    }

    fn bump_level(&mut self) {
        self.level_version += 1;
        let _ = self.level_tx.send(self.level_version);
    }
}

// ---------------------------------------------------------------------------
// Handle
// ---------------------------------------------------------------------------

/// The single handle an app holds for a publication.
/// Contains no reference to any owner type.
pub struct Publication {
    pub id: PublicationId,
    state_rx: watch::Receiver<PublicationState>,
}

impl Publication {
    pub fn current(&self) -> PublicationState {
        self.state_rx.borrow().clone()
    }

    /// Waits until the state changes. Returns `Err` only if Publications
    /// dropped the sender (i.e. the session ended).
    pub async fn changed(&mut self) -> Result<(), watch::error::RecvError> {
        self.state_rx.changed().await
    }
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

pub struct PublicationsDriver {
    inner: Arc<Mutex<Inner>>,
    store: Arc<TestStore>,
    accounts: Arc<Accounts>,
    events: Events,
    completion_tx: mpsc::UnboundedSender<SigningCompletion>,
    completion_rx: mpsc::UnboundedReceiver<SigningCompletion>,
    signer_rx: mpsc::UnboundedReceiver<(PublicKey, Arc<dyn Signer>)>,
    /// Closed when the Publications owner drops; signals the driver to shut down.
    session_rx: watch::Receiver<bool>,
}

impl PublicationsDriver {
    pub async fn run(mut self) {
        loop {
            tokio::select! {
                maybe = self.completion_rx.recv() => {
                    let Some(completion) = maybe else { break; };
                    self.handle_completion(completion);
                }
                maybe = self.signer_rx.recv() => {
                    let Some((pubkey, _signer)) = maybe else { break; };
                    self.handle_new_signer(pubkey);
                }
                result = self.session_rx.changed() => {
                    // session_rx.changed() returns Err when Publications drops its
                    // session_tx sender — that is the signal to shut down.
                    if result.is_err() { break; }
                }
            }
        }
    }

    fn handle_completion(&self, completion: SigningCompletion) {
        let SigningCompletion { pub_id, generation, result } = completion;

        // --- check stale & get data ---
        let (builder, event, new_state) = {
            let inner = self.inner.lock().unwrap();
            let Some(record) = inner.records.get(&pub_id) else { return; };
            if inner.instance_failed { return; }
            if record.generation != generation { return; } // stale result
            match record.state {
                MaterializationState::Signing => {}
                _ => return, // unexpected
            }
            match result {
                SigningResult::Signed(ref event) => {
                    (
                        record.builder.clone(),
                        Some(event.clone()),
                        MaterializationState::AwaitingEventsAcceptance {
                            candidate_id: event.id,
                        },
                    )
                }
                SigningResult::Refused(ref reason) => {
                    (record.builder.clone(), None, MaterializationState::SigningRefused(reason.clone()))
                }
            }
        };

        match new_state {
            MaterializationState::SigningRefused(_) => {
                self.transition_and_commit(pub_id, new_state, "SigningRefused");
            }
            MaterializationState::AwaitingEventsAcceptance { candidate_id } => {
                let event = event.unwrap();
                // S-3: commit AwaitingEventsAcceptance BEFORE calling events.accept()
                let committed = self.transition_and_commit(
                    pub_id,
                    MaterializationState::AwaitingEventsAcceptance { candidate_id },
                    "AwaitingEventsAcceptance",
                );
                if !committed { return; }

                // Effect: accept the event
                let accept_result = self.events.accept(event);
                let final_state = match accept_result {
                    AcceptResult::Accepted(event_id) => {
                        MaterializationState::AcceptedByEvents { event_id }
                    }
                    AcceptResult::Refused(_) => MaterializationState::EventRefused,
                    AcceptResult::Failed(_) => MaterializationState::EventAcceptanceFailed,
                };
                self.transition_and_commit(pub_id, final_state, label_for_state_after_accept(&accept_result));
                let _ = builder; // suppress unused warning
            }
            _ => unreachable!(),
        }
    }

    fn handle_new_signer(&self, pubkey: PublicKey) {
        // Collect pubs awaiting a signature from this author.
        let waiting: Vec<PublicationId> = {
            let inner = self.inner.lock().unwrap();
            if inner.instance_failed { return; }
            inner
                .records
                .values()
                .filter(|r| {
                    r.author == pubkey
                        && r.state == MaterializationState::AwaitingSignature
                })
                .map(|r| r.pub_id)
                .collect()
        };

        for pub_id in waiting {
            self.try_start_signing(pub_id);
        }
    }

    /// Transition `pub_id` to `Signing`, commit to store, then call accounts.sign().
    /// Returns true if signing was started.
    fn try_start_signing(&self, pub_id: PublicationId) -> bool {
        let (builder, author, generation) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.instance_failed { return false; }
            let Some(record) = inner.records.get_mut(&pub_id) else { return false; };
            if record.state != MaterializationState::AwaitingSignature { return false; }
            if !self.accounts.is_available_for(&record.author) { return false; }
            let builder = record.builder.clone().expect("try_start_signing called on publish_signed record");
            record.generation += 1;
            record.state = MaterializationState::Signing;
            let generation = record.generation;
            let author = record.author;
            record.broadcast(false);
            inner.bump_level();
            (builder, author, generation)
        };

        // S-3: commit Signing BEFORE calling accounts.sign()
        if let Err(_) = self.store.write(StoredPublication {
            pub_id,
            state_label: "Signing",
        }) {
            self.handle_store_failure();
            return false;
        }

        // Effect: dispatch signing
        let _ = self.accounts.sign(
            pub_id,
            generation,
            builder,
            author,
            self.completion_tx.clone(),
        );
        true
    }

    /// Transition a record to `new_state`, commit to store, broadcast.
    /// Returns `false` if the store write failed (instance failure triggered).
    fn transition_and_commit(
        &self,
        pub_id: PublicationId,
        new_state: MaterializationState,
        label: &'static str,
    ) -> bool {
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.instance_failed { return false; }
            let Some(record) = inner.records.get_mut(&pub_id) else { return false; };
            record.state = new_state;
            record.broadcast(false);
            inner.bump_level();
        }

        if let Err(_) = self.store.write(StoredPublication {
            pub_id,
            state_label: label,
        }) {
            self.handle_store_failure();
            return false;
        }
        true
    }

    fn handle_store_failure(&self) {
        self.inner.lock().unwrap().fail_all();
    }
}

fn label_for_state_after_accept(result: &AcceptResult) -> &'static str {
    match result {
        AcceptResult::Accepted(_) => "AcceptedByEvents",
        AcceptResult::Refused(_) => "EventRefused",
        AcceptResult::Failed(_) => "EventAcceptanceFailed",
    }
}

// ---------------------------------------------------------------------------
// Publications owner
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct InstanceFailed;

pub struct Publications {
    inner: Arc<Mutex<Inner>>,
    store: Arc<TestStore>,
    accounts: Arc<Accounts>,
    events: Events,
    completion_tx: mpsc::UnboundedSender<SigningCompletion>,
    level_rx: watch::Receiver<u64>,
    /// Dropped when Publications drops; signals the driver to shut down.
    _session_tx: watch::Sender<bool>,
}

impl Publications {
    pub fn new(
        store: Arc<TestStore>,
        accounts: Arc<Accounts>,
        signer_rx: mpsc::UnboundedReceiver<(PublicKey, Arc<dyn Signer>)>,
        events: Events,
    ) -> (Self, PublicationsDriver) {
        let (level_tx, level_rx) = watch::channel(0u64);
        let (completion_tx, completion_rx) = mpsc::unbounded_channel();
        let (_session_tx, session_rx) = watch::channel(true);

        let inner = Arc::new(Mutex::new(Inner {
            records: HashMap::new(),
            instance_failed: false,
            level_version: 0,
            level_tx,
        }));

        let publications = Self {
            inner: inner.clone(),
            store: store.clone(),
            accounts: accounts.clone(),
            events: events.clone(),
            completion_tx: completion_tx.clone(),
            level_rx,
            _session_tx,
        };

        let driver = PublicationsDriver {
            inner,
            store,
            accounts,
            events,
            completion_tx,
            completion_rx,
            signer_rx,
            session_rx,
        };

        (publications, driver)
    }

    /// Publish an unsigned event. Commits to store before returning the handle.
    /// If a signer is already attached, starts signing immediately.
    pub fn publish_unsigned(
        &self,
        builder: EventBuilder,
        write_relays: WriteRelays,
    ) -> Result<Publication, InstanceFailed> {
        let author = builder.author;
        let pub_id = PublicationId::new();

        let state_rx = {
            let mut inner = self.inner.lock().unwrap();
            if inner.instance_failed {
                return Err(InstanceFailed);
            }

            let initial_state = PublicationState {
                id: pub_id,
                write_relays: write_relays.clone(),
                materialization: MaterializationState::AwaitingSignature,
                instance_failed: false,
            };
            let (state_tx, state_rx) = watch::channel(initial_state);

            let record = PubRecord {
                pub_id,
                builder: Some(builder),
                author,
                write_relays,
                state: MaterializationState::AwaitingSignature,
                generation: 0,
                state_tx,
            };
            inner.records.insert(pub_id, record);
            inner.bump_level();
            state_rx
        };

        // S-3: commit AwaitingSignature BEFORE returning the handle
        self.store.write(StoredPublication {
            pub_id,
            state_label: "AwaitingSignature",
        }).map_err(|_| {
            self.inner.lock().unwrap().fail_all();
            InstanceFailed
        })?;

        let publication = Publication { id: pub_id, state_rx };

        // If signer is already attached, try to start signing now.
        // The driver will also pick up signer attachments that arrive later.
        if self.accounts.is_available_for(&author) {
            self.do_start_signing(pub_id, author);
        }

        Ok(publication)
    }

    /// Publish an already-signed event. Commits to store and calls events.accept().
    pub fn publish_signed(
        &self,
        event: Event,
        write_relays: WriteRelays,
    ) -> Result<Publication, InstanceFailed> {
        let pub_id = PublicationId::new();
        let event_id = event.id;
        let author = event.author;
        let candidate_id = event_id;

        let state_rx = {
            let mut inner = self.inner.lock().unwrap();
            if inner.instance_failed {
                return Err(InstanceFailed);
            }

            let initial_state = PublicationState {
                id: pub_id,
                write_relays: write_relays.clone(),
                materialization: MaterializationState::AwaitingEventsAcceptance { candidate_id },
                instance_failed: false,
            };
            let (state_tx, state_rx) = watch::channel(initial_state);

            let record = PubRecord {
                pub_id,
                builder: None,
                author,
                write_relays,
                state: MaterializationState::AwaitingEventsAcceptance { candidate_id },
                generation: 0,
                state_tx,
            };
            inner.records.insert(pub_id, record);
            inner.bump_level();
            state_rx
        };

        // S-3: commit AwaitingEventsAcceptance BEFORE calling events.accept()
        self.store.write(StoredPublication {
            pub_id,
            state_label: "AwaitingEventsAcceptance",
        }).map_err(|_| {
            self.inner.lock().unwrap().fail_all();
            InstanceFailed
        })?;

        let publication = Publication { id: pub_id, state_rx };

        // Effect: accept the event
        let accept_result = self.events.accept(event);
        let final_state = match &accept_result {
            AcceptResult::Accepted(eid) => MaterializationState::AcceptedByEvents { event_id: *eid },
            AcceptResult::Refused(_) => MaterializationState::EventRefused,
            AcceptResult::Failed(_) => MaterializationState::EventAcceptanceFailed,
        };
        let label = label_for_state_after_accept(&accept_result);

        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(record) = inner.records.get_mut(&pub_id) {
                record.state = final_state;
                record.broadcast(false);
            }
            inner.bump_level();
        }

        self.store.write(StoredPublication {
            pub_id,
            state_label: label,
        }).map_err(|_| {
            self.inner.lock().unwrap().fail_all();
            InstanceFailed
        })?;

        Ok(publication)
    }

    /// Retrieve a handle to an existing publication.
    pub fn get(&self, id: PublicationId) -> Option<Publication> {
        let inner = self.inner.lock().unwrap();
        inner.records.get(&id).map(|r| Publication {
            id,
            state_rx: r.state_tx.subscribe(),
        })
    }

    /// A receiver that advances whenever any Publication's state changes.
    /// Used by Subscriptions for dual-level re-derivation.
    pub fn level_rx(&self) -> watch::Receiver<u64> {
        self.level_rx.clone()
    }

    /// Count of publications in AwaitingSignature or Signing state.
    /// Used by Subscriptions to derive pending_publications.
    pub fn pending_count(&self) -> usize {
        let inner = self.inner.lock().unwrap();
        inner
            .records
            .values()
            .filter(|r| {
                matches!(
                    r.state,
                    MaterializationState::AwaitingSignature | MaterializationState::Signing
                )
            })
            .count()
    }

    /// Whether this instance has encountered a store failure.
    pub fn is_failed(&self) -> bool {
        self.inner.lock().unwrap().instance_failed
    }

    // Internal: start signing from Publications (not driver). Same logic as driver's.
    fn do_start_signing(&self, pub_id: PublicationId, author: PublicKey) {
        let (builder, generation) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.instance_failed { return; }
            let Some(record) = inner.records.get_mut(&pub_id) else { return; };
            if record.state != MaterializationState::AwaitingSignature { return; }
            let builder = record.builder.clone().unwrap();
            record.generation += 1;
            record.state = MaterializationState::Signing;
            let generation = record.generation;
            record.broadcast(false);
            inner.bump_level();
            (builder, generation)
        };

        // S-3: commit Signing BEFORE calling accounts.sign()
        if let Err(_) = self.store.write(StoredPublication {
            pub_id,
            state_label: "Signing",
        }) {
            self.inner.lock().unwrap().fail_all();
            return;
        }

        let _ = self.accounts.sign(
            pub_id,
            generation,
            builder,
            author,
            self.completion_tx.clone(),
        );
    }
}
