//! Thin production assembly for the Slice 1 owners.

use fava_accounts::{AccountError, Accounts, AccountsSnapshot, SignError, Signer};
use fava_events::{AcceptanceError, Clock, EventRecord, EventStore, Events, RelayUrl, SystemClock};
use fava_publications::{PublicationStore, Publications};
use fava_relays::{
    AuthenticationPolicy, ConnectionAttemptId, ConnectionId, Decline, Effect,
    ReadDemand as RelayReadDemand, ReadDemandId, Relays, SendDemand as RelaySendDemand,
    SendDemandId, SettledSend,
};
use fava_subscriptions::{
    ClosedQuery, ClosedSubscription, LocalFirstSubscriptions, ProjectedQuery, Projection, Query,
    Subscription, Subscriptions,
};
use fava_transport_websocket::InboundFrame;
use nostr::prelude::{Event, EventBuilder, PublicKey};
use serde_json::Value;
use std::sync::Arc;

/// Assembly and delegation only. Events and Subscriptions retain their own truth.
///
/// A store is mandatory; there is no hidden default assembly.
///
/// ```compile_fail
/// use fava::Fava;
/// let _ = Fava::new();
/// ```
pub struct Fava<
    P: PublicationStore,
    S: EventStore,
    C: Clock = SystemClock,
    A: AuthenticationPolicy = Decline,
> {
    accounts: Accounts,
    events: Events<S, C>,
    subscriptions: Subscriptions<S, C>,
    publications: Publications<P, S, C>,
    relays: Arc<std::sync::Mutex<Relays<A>>>,
    relay_changes: tokio::sync::Mutex<tokio::sync::watch::Receiver<fava_relays::RelayRevision>>,
}

impl<P: PublicationStore, S: EventStore, C: Clock, A: AuthenticationPolicy> Fava<P, S, C, A> {
    /// Assemble pre-existing owners. Fava retains no domain state and makes no
    /// cross-owner policy decision; it only rereads their public levels.
    pub fn new(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        relays: Relays<A>,
    ) -> Self {
        let subscriptions = Subscriptions::with_accounts(events.clone(), accounts.clone());
        let relays = Arc::new(std::sync::Mutex::new(relays));
        let demand_subscriptions = subscriptions.clone();
        let demand_publications = publications.clone();
        let demand_relays = Arc::clone(&relays);
        tokio::spawn(async move {
            let mut reads_changed = demand_subscriptions.subscribe_demand_changes();
            let mut publications_changed = demand_publications.subscribe_changes();
            loop {
                tokio::select! {
                    changed = reads_changed.changed() => if changed.is_err() { return; },
                    changed = publications_changed.changed() => if changed.is_err() { return; },
                }
                demand_publications.advance_signing();
                demand_publications.advance_event_acceptance();
                let reads = demand_subscriptions
                    .read_demand()
                    .into_iter()
                    .map(|demand| RelayReadDemand {
                        id: ReadDemandId(demand.id),
                        relay: demand.relay,
                        filter: demand.filter,
                        contributors: demand.contributors,
                        relay_author_qualified: demand.relay_author_qualified,
                    });
                let sends = demand_publications
                    .current()
                    .send_demand()
                    .into_iter()
                    .map(|demand| RelaySendDemand {
                        id: SendDemandId(demand.publication_id().get()),
                        relay: demand.relay().clone(),
                        event: demand.event().clone(),
                    });
                demand_relays
                    .lock()
                    .expect("relays lock poisoned")
                    .sync(reads, sends);
            }
        });
        let relay_changes = relays
            .lock()
            .expect("relays lock poisoned")
            .subscribe_changes();
        Self {
            accounts,
            events,
            subscriptions,
            publications,
            relays,
            relay_changes: tokio::sync::Mutex::new(relay_changes),
        }
    }

    pub fn accounts(&self) -> &Accounts {
        &self.accounts
    }

    pub fn current_account(&self) -> Option<PublicKey> {
        self.accounts.current_account()
    }

    pub fn account_state(&self) -> AccountsSnapshot {
        self.accounts.current()
    }

    pub fn add_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.add_account(account)
    }

    pub fn add_signer(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError> {
        self.accounts.add_signer(signer)
    }

    pub fn replace_signer(&self, signer: Arc<dyn Signer>) -> Result<(), AccountError> {
        self.accounts.replace_signer(signer)
    }

    pub fn remove_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.remove_account(account)
    }

    pub fn select_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.select_account(account)
    }

    pub fn clear_current_account(&self) {
        self.accounts.clear_current_account();
    }

    pub fn can_sign_as(&self, account: PublicKey) -> bool {
        self.accounts.can_sign_as(account)
    }

    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.accounts.sign(event, None)
    }

    pub fn with_account(&self, account: PublicKey) -> ActingAs<'_, P, S, C, A> {
        ActingAs {
            fava: self,
            account,
        }
    }

    pub fn events(&self) -> &Events<S, C> {
        &self.events
    }

    pub fn subscriptions(&self) -> &Subscriptions<S, C> {
        &self.subscriptions
    }

    /// The retained Publications owner and its complete durable level.
    pub fn publications(&self) -> &Publications<P, S, C> {
        &self.publications
    }

    pub fn local_first_subscriptions(&self) -> LocalFirstSubscriptions<P, S, C> {
        LocalFirstSubscriptions::new(self.subscriptions.clone(), self.publications.clone())
    }

    pub fn accept(
        &self,
        event: Event,
        source: Option<RelayUrl>,
    ) -> Result<EventRecord, AcceptanceError<S::Error>> {
        self.events.accept(event, source)
    }

    /// Complete `Effect::AcceptEvent` through the assembly boundary. Relays
    /// supplies the exact serving relay; Events remains the sole acceptance
    /// authority.
    pub fn relay_event_accepted(
        &self,
        relay: RelayUrl,
        event: Event,
    ) -> Result<EventRecord, AcceptanceError<S::Error>> {
        self.accept(event, Some(relay))
    }

    pub fn subscribe(&self, query: Query) -> Result<Subscription<S, C>, S::Error> {
        self.subscriptions.subscribe(query)
    }

    pub fn subscribe_closed<T, Q>(
        &self,
        query: ClosedQuery,
        projection: Q,
    ) -> Result<ClosedSubscription<T>, S::Error>
    where
        T: Clone + Send + Sync + 'static,
        Q: Projection<T>,
    {
        self.subscriptions.subscribe_closed(query, projection)
    }

    pub fn subscribe_projected<T>(
        &self,
        query: ProjectedQuery<T>,
    ) -> Result<ClosedSubscription<T>, S::Error>
    where
        T: Clone + Send + Sync + 'static,
    {
        self.subscriptions.subscribe_projected(query)
    }

    /// Reread the complete Subscription and Publications demand levels and
    /// pass them to the sole Relays owner. Notifications never carry demand.
    pub fn sync_relays(&self) {
        self.publications.advance_signing();
        self.publications.advance_event_acceptance();
        let reads = self
            .subscriptions
            .read_demand()
            .into_iter()
            .map(|demand| RelayReadDemand {
                id: ReadDemandId(demand.id),
                relay: demand.relay,
                filter: demand.filter,
                contributors: demand.contributors,
                relay_author_qualified: demand.relay_author_qualified,
            });
        let sends = self
            .publications
            .current()
            .send_demand()
            .into_iter()
            .map(|demand| RelaySendDemand {
                id: SendDemandId(demand.publication_id().get()),
                relay: demand.relay().clone(),
                event: demand.event().clone(),
            });
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .sync(reads, sends);
    }

    /// Transport effects are executed by the assembly runtime. Exposing the
    /// queue also permits a platform-specific runtime without a second relay
    /// implementation.
    pub fn take_relay_effects(&self) -> Vec<Effect> {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .take_effects()
    }

    /// Await a wake-only Relays owner revision. After it wakes, drain effects
    /// and reread any current relay level; no caller needs to poll.
    pub async fn relays_changed(&self) {
        let mut changes = self.relay_changes.lock().await;
        let _ = changes.changed().await;
    }

    /// The next Relays-owned backoff deadline. The application awaits this
    /// level and calls `advance_relays_to` when it arrives; it never polls.
    pub fn relay_wake_at(&self) -> Option<u64> {
        self.relays.lock().expect("relays lock poisoned").wake_at()
    }

    /// Advance the Relays owner's scheduled-backoff clock.
    pub fn advance_relays_to(&self, now: u64) {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .advance_to(now);
    }

    /// Complete terminal send outcomes that Publications must durably consume
    /// through `record_delivery`. Repeated reads are intentionally safe.
    pub fn settled_sends(&self) -> Vec<SettledSend> {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .settled_sends()
    }

    pub fn relays(&self) -> Vec<fava_relays::RelayState> {
        self.relays.lock().expect("relays lock poisoned").relays()
    }

    /// Ask the stable relay view to refresh its NIP-11 document.
    pub fn reload_relay_document(&self, relay: &RelayUrl) {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .reload_document(relay);
    }

    /// Complete the exact NIP-11 load requested by `Effect::LoadDocument`.
    /// The load token prevents an obsolete HTTP response from replacing a
    /// newer document request.
    pub fn relay_document_loaded(
        &self,
        relay: &RelayUrl,
        load: u64,
        result: Result<Value, String>,
    ) {
        let mut relays = self.relays.lock().expect("relays lock poisoned");
        match result {
            Ok(fields) => relays.nip11_loaded(relay, load, fields),
            Err(reason) => relays.nip11_failed(relay, load, reason),
        }
    }

    /// Return an exact transport completion to the Relays owner, then reread
    /// level demand. Platform runtimes obtain the attempt from `Effect::Connect`.
    pub fn relay_connected(
        &self,
        relay: &RelayUrl,
        attempt: ConnectionAttemptId,
    ) -> Option<ConnectionId> {
        let connection = self
            .relays
            .lock()
            .expect("relays lock poisoned")
            .connected(relay, attempt);
        self.sync_relays();
        connection
    }

    /// Feed one decoded WebSocket frame into its exact Relays-owned socket.
    pub fn relay_received(&self, relay: &RelayUrl, connection: ConnectionId, frame: InboundFrame) {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .receive(relay, connection, frame);
    }

    pub fn relay_connect_failed(
        &self,
        relay: &RelayUrl,
        attempt: ConnectionAttemptId,
        reason: impl Into<String>,
    ) {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .connect_failed(relay, attempt, reason);
    }

    pub fn relay_socket_lost(
        &self,
        relay: &RelayUrl,
        connection: ConnectionId,
        reason: impl Into<String>,
    ) {
        self.relays
            .lock()
            .expect("relays lock poisoned")
            .socket_lost(relay, connection, reason);
    }
}

/// A one-call account override. It never changes Accounts' current selection.
pub struct ActingAs<
    'a,
    P: PublicationStore,
    S: EventStore,
    C: Clock = SystemClock,
    A: AuthenticationPolicy = Decline,
> {
    fava: &'a Fava<P, S, C, A>,
    account: PublicKey,
}

impl<P: PublicationStore, S: EventStore, C: Clock, A: AuthenticationPolicy>
    ActingAs<'_, P, S, C, A>
{
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.fava.accounts.sign(event, Some(self.account))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use fava_event_store_memory::MemoryEventStore;
    use fava_events::{Events, ManualClock};
    use fava_publications::{MemoryPublicationStore, Publications};
    use fava_relays::{Effect, RelayDocumentState, Relays};
    use fava_signer_local::LocalSigner;
    use fava_subscriptions::Query;
    use nostr::prelude::{EventBuilder, Filter, Keys, Kind, Timestamp};

    use super::Fava;

    #[tokio::test]
    async fn assembly_requires_a_store_and_opens_a_complete_empty_level() {
        let clock = ManualClock::new(Timestamp::from_secs(1));
        let accounts = fava_accounts::Accounts::new();
        let events = Events::with_clock(MemoryEventStore::new(), clock.clone()).unwrap();
        let publications = Publications::with_clock(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let fava = Fava::new(accounts, events, publications, Relays::new());
        let subscription = fava
            .subscribe(Query::from([Filter::new()], []).unwrap())
            .unwrap();
        assert_eq!(subscription.current().events_revision().get(), 0);
        assert!(subscription.current().events().is_empty());
    }

    #[tokio::test]
    async fn account_override_signs_exactly_once_without_mutating_events_or_current_account() {
        let clock = ManualClock::new(Timestamp::from_secs(1));
        let accounts = fava_accounts::Accounts::new();
        let events = Events::with_clock(MemoryEventStore::new(), clock.clone()).unwrap();
        let publications = Publications::with_clock(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let fava = Fava::new(accounts, events, publications, Relays::new());
        let alice = Keys::generate();
        let alice_public_key = alice.public_key();
        let bob = Keys::generate();
        fava.add_signer(Arc::new(LocalSigner::new(alice))).unwrap();
        fava.add_signer(Arc::new(LocalSigner::new(bob.clone())))
            .unwrap();
        fava.select_account(alice_public_key).unwrap();

        let signed = fava
            .with_account(bob.public_key())
            .sign(EventBuilder::new(Kind::TextNote, "direct"))
            .unwrap();

        assert_eq!(signed.pubkey, bob.public_key());
        assert_eq!(fava.current_account(), Some(alice_public_key));
        assert_eq!(fava.events().current().unwrap().accepted_len(), 0);
    }

    #[tokio::test]
    async fn relay_effect_signal_wakes_for_new_work_and_document_completion_is_qualified() {
        let accounts = fava_accounts::Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let fava = Fava::new(accounts, events, publications, Relays::new());
        let relay = fava_events::RelayUrl::parse("wss://relay.example").unwrap();

        let changed = fava.relays_changed();
        fava.reload_relay_document(&relay);
        tokio::time::timeout(std::time::Duration::from_millis(100), changed)
            .await
            .expect("new relay work wakes the runtime");
        let first = fava
            .take_relay_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::LoadDocument { load, .. } => Some(load),
                _ => None,
            })
            .expect("first NIP-11 load");

        fava.reload_relay_document(&relay);
        let second = fava
            .take_relay_effects()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::LoadDocument { load, .. } => Some(load),
                _ => None,
            })
            .expect("replacement NIP-11 load");
        assert_ne!(first, second);

        fava.relay_document_loaded(&relay, first, Ok(serde_json::json!({"name": "stale"})));
        assert!(matches!(
            fava.relays()[0].document,
            RelayDocumentState::Loading { load, .. } if load == second
        ));
        fava.relay_document_loaded(&relay, second, Ok(serde_json::json!({"name": "current"})));
        assert!(matches!(
            fava.relays()[0].document,
            RelayDocumentState::Loaded { .. }
        ));
    }
}
