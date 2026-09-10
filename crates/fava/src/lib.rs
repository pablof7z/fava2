//! Thin production assembly for autonomous Fava domain owners.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Arc, Mutex};

use fava_accounts::{AccountError, Accounts, AccountsSnapshot, SignError, Signer};
use fava_events::{AcceptanceError, Clock, EventRecord, EventStore, Events, RelayUrl, SystemClock};
use fava_live::Live;
use fava_publications::{
    DeliveryState, EventBuilderExt, Publication, PublicationId, PublicationInput,
    PublicationRoutes, PublicationStore, Publications, PublicationsCondition, PublishError,
    RoutedPublicationDescription, WriteRelays,
};
use fava_queries::Query;
use fava_relays::{
    AuthenticationPolicy, AuthenticationSigner, BoxFuture, EventAcceptance, EventAcceptor,
    RelayDocumentRead, RelayRead, RelaySend, RelaySendEnd, RelaySendPhase, RelaySendState, Relays,
    Transport,
};
#[cfg(test)]
use fava_routing::DestinationReason;
use fava_routing::{Route, RouteRequest, Routers};
use fava_subscriptions::{Subscription, Subscriptions};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, Tag};
use tokio::sync::watch;
use tokio_util::task::{TaskTracker, task_tracker::TrackedFuture};

/// Bookkeeping for this assembly's attachment and adapter jobs, not another
/// domain owner. Admission is synchronous; completion includes future drops.
struct AssemblyWork {
    stopped: Mutex<bool>,
    tasks: TaskTracker,
}

impl AssemblyWork {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            stopped: Mutex::new(false),
            tasks: TaskTracker::new(),
        })
    }

    fn track<F: Future>(&self, future: F) -> Option<TrackedFuture<F>> {
        let stopped = self.stopped.lock().expect("assembly admission poisoned");
        if !*stopped {
            return Some(self.tasks.track_future(future));
        }
        drop(stopped);
        drop(future);
        None
    }

    fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        *self.stopped.lock().expect("assembly admission poisoned") = true;
        self.tasks.close();
        let tasks = self.tasks.clone();
        async move { tasks.wait().await }
    }
}

struct EventsAccess<S: EventStore, C: Clock>(Events<S, C>, Arc<AssemblyWork>);

impl<S: EventStore, C: Clock> EventAcceptor for EventsAccess<S, C> {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
        let events = self.0.clone();
        let tasks = self.1.tasks.clone();
        let work = async move {
            tasks
                .spawn_blocking(move || match events.accept(event, Some(relay)) {
                    Ok(_) => EventAcceptance::Accepted,
                    Err(AcceptanceError::BadId) => {
                        EventAcceptance::Invalid("invalid event id".into())
                    }
                    Err(AcceptanceError::BadSignature) => {
                        EventAcceptance::Invalid("invalid event signature".into())
                    }
                    Err(AcceptanceError::Indeterminate(_)) => EventAcceptance::Indeterminate(
                        "Events commit outcome is indeterminate".into(),
                    ),
                    Err(AcceptanceError::Store(_)) => {
                        EventAcceptance::Failed("Events store rejected acceptance".into())
                    }
                    Err(AcceptanceError::ExpiryBlocked) => {
                        EventAcceptance::Failed("Events expiry recovery is blocked".into())
                    }
                    Err(AcceptanceError::Closed) => {
                        EventAcceptance::Failed("Events owner is closed".into())
                    }
                })
                .await
                .unwrap_or_else(|error| {
                    EventAcceptance::Failed(format!("Events acceptance task failed: {error}"))
                })
        };
        match self.1.track(work) {
            Some(work) => Box::pin(work),
            None => Box::pin(async { EventAcceptance::Failed("Fava assembly is closed".into()) }),
        }
    }
}

struct AccountsAuthenticationSigner(Accounts, Arc<AssemblyWork>);

impl AuthenticationSigner for AccountsAuthenticationSigner {
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>> {
        let accounts = self.0.clone();
        let tasks = self.1.tasks.clone();
        let work = async move {
            let mut availability = accounts.live();
            while !accounts.can_sign_as(account) {
                availability
                    .changed()
                    .await
                    .map_err(|_| "Accounts closed before signer became available".to_string())?;
            }
            tasks
                .spawn_blocking(move || {
                    accounts
                        .sign(
                            EventBuilder::new(Kind::from(22242), "")
                                .tag_value(
                                    Tag::parse(["relay", relay.as_str()])
                                        .map_err(|error| error.to_string())?,
                                )
                                .map_err(|error| format!("{error:?}"))?
                                .tag_value(
                                    Tag::parse(["challenge", challenge.as_str()])
                                        .map_err(|error| error.to_string())?,
                                )
                                .map_err(|error| format!("{error:?}"))?,
                            Some(account),
                        )
                        .map_err(|error| error.to_string())
                })
                .await
                .map_err(|error| format!("authentication signing task failed: {error}"))?
        };
        match self.1.track(work) {
            Some(work) => Box::pin(work),
            None => Box::pin(async { Err("Fava assembly is closed".into()) }),
        }
    }
}

struct PublicationRouting<S: EventStore, C: Clock> {
    subscriptions: Subscriptions<S, C>,
}
impl<S: EventStore, C: Clock> PublicationRoutes for PublicationRouting<S, C> {
    fn route(&self, description: &RoutedPublicationDescription) -> Route {
        self.subscriptions.route(RouteRequest::publication(
            description.author(),
            description.kind(),
            description.tags().clone(),
            description.recipients().iter().copied(),
        ))
    }
}

/// Assembly and delegation only; each domain owner retains its own truth.
pub struct Fava<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    accounts: Accounts,
    events: Events<S, C>,
    subscriptions: Subscriptions<S, C>,
    publications: Publications<P, S, C>,
    relays: Relays,
    assembly_shutdown: watch::Sender<bool>,
    assembly: Arc<AssemblyWork>,
}

impl<P: PublicationStore, S: EventStore, C: Clock> Drop for Fava<P, S, C> {
    fn drop(&mut self) {
        drop(self.shutdown());
    }
}

impl<P: PublicationStore, S: EventStore, C: Clock> Fava<P, S, C> {
    /// Production assembly with the WebSocket/NIP-11 adapter and declining
    /// authentication policy. No application relay driver is required.
    pub fn new(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
    ) -> Self {
        let assembly = AssemblyWork::new();
        let relays = Relays::new(
            Arc::new(WebSocketTransport::new()),
            Arc::new(EventsAccess(events.clone(), assembly.clone())),
        );
        Self::assemble(accounts, events, publications, relays, assembly)
    }

    /// Assembly seam used by platform transports and deterministic fixtures.
    pub fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self {
        let assembly = AssemblyWork::new();
        let relays = Relays::with_authentication(
            transport,
            Arc::new(EventsAccess(events.clone(), assembly.clone())),
            policy,
            Arc::new(AccountsAuthenticationSigner(
                accounts.clone(),
                assembly.clone(),
            )),
        );
        Self::assemble(accounts, events, publications, relays, assembly)
    }

    fn assemble(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        relays: Relays,
        assembly: Arc<AssemblyWork>,
    ) -> Self {
        let subscriptions = Subscriptions::with_accounts_publications_and_relays(
            events.clone(),
            accounts.clone(),
            publications.clone(),
            relays.clone(),
        );
        let (assembly_shutdown, _) = watch::channel(false);
        start_delivery_attachment(
            publications.clone(),
            relays.clone(),
            assembly_shutdown.subscribe(),
            assembly.clone(),
        );
        Self {
            accounts,
            events,
            subscriptions,
            publications,
            relays,
            assembly_shutdown,
            assembly,
        }
    }

    pub fn with_routing(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        routers: Routers,
    ) -> Self {
        let fava = Self::new(accounts, events, publications);
        fava.subscriptions.install_routing(routers);
        fava.publications
            .install_routing(Arc::new(PublicationRouting {
                subscriptions: fava.subscriptions.execution_clone(),
            }));
        fava
    }

    pub fn accounts(&self) -> Accounts {
        self.accounts.clone()
    }
    pub fn log_in(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError> {
        let account = self.accounts.add_signer(signer)?;
        self.accounts.select_account(account)?;
        Ok(account)
    }
    pub fn switch_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.select_account(account)
    }
    pub fn log_out(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.remove_account(account)
    }
    pub fn current_account(&self) -> Option<PublicKey> {
        self.accounts.current_account()
    }
    pub fn account_state(&self) -> Arc<AccountsSnapshot> {
        self.accounts.snapshot()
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
    pub fn publish(
        &self,
        publication: impl Into<PublicationInput>,
    ) -> Result<Publication<P, S, C>, PublishError> {
        let publication = publication.into();
        validate_app_publication(&publication)?;
        self.publications.publish(publication)
    }
    pub fn to(&self, relays: impl IntoIterator<Item = RelayUrl>) -> WriteAt<'_, P, S, C> {
        WriteAt {
            fava: self,
            relays: WriteRelays::to(relays),
            account: None,
        }
    }
    pub fn with_account(&self, account: PublicKey) -> ActingAs<'_, P, S, C> {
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
    pub fn publications(&self) -> Publications<P, S, C> {
        self.publications.clone()
    }
    pub fn publication(&self, id: PublicationId) -> Option<Publication<P, S, C>> {
        self.publications
            .current()
            .publication(id)
            .map(|_| self.publications.publication(id))
    }
    pub fn accept(
        &self,
        event: Event,
        source: Option<RelayUrl>,
    ) -> Result<EventRecord, AcceptanceError<S::Error>> {
        self.events.accept(event, source)
    }
    pub fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, S::Error>
    where
        T: Send + Sync + 'static,
    {
        self.subscriptions.subscribe(query)
    }

    /// Direct retained operation APIs for protocol-level consumers.
    pub fn relay_read(
        &self,
        relay: RelayUrl,
        filters: impl IntoIterator<Item = Filter>,
    ) -> RelayRead {
        self.relays.read(relay, filters)
    }
    pub fn relay_send(&self, relay: RelayUrl, event: Event) -> RelaySend {
        self.relays.send(relay, event)
    }
    pub fn relay_document(&self, relay: RelayUrl) -> RelayDocumentRead {
        self.relays.document(relay)
    }
    /// Stops admission synchronously. Await the owned future for all assembly
    /// and domain tasks, including started blocking jobs, to release resources.
    /// Drop independently retained owner/store/Publication handles before
    /// reopening storage; immutable snapshots may remain readable throughout.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<P, S, C> {
        let assembly = self.assembly.shutdown();
        self.assembly_shutdown.send_replace(true);
        let subscriptions = self.subscriptions.shutdown();
        let publications = self.publications.shutdown();
        let relays = self.relays.shutdown();
        let events = self.events.shutdown();
        async move {
            tokio::join!(assembly, subscriptions, publications, relays, events);
        }
    }
}

fn start_delivery_attachment<P: PublicationStore, S: EventStore, C: Clock>(
    publications: Publications<P, S, C>,
    relays: Relays,
    shutdown: watch::Receiver<bool>,
    assembly: Arc<AssemblyWork>,
) {
    spawn_delivery_attachment(
        publications,
        relays,
        shutdown,
        assembly,
        #[cfg(test)]
        None,
    );
}

#[cfg(test)]
struct DeliveryAttachmentProbe {
    withdrawal: Option<(
        tokio::sync::oneshot::Sender<RelaySend>,
        std::sync::mpsc::Receiver<()>,
    )>,
    retained: tokio::sync::mpsc::UnboundedSender<Arc<RelaySendState>>,
    observer_stopped: tokio::sync::mpsc::UnboundedSender<()>,
}

#[cfg(test)]
struct DeliveryObserverDrop(tokio::sync::mpsc::UnboundedSender<()>);

#[cfg(test)]
impl Drop for DeliveryObserverDrop {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

type DeliveryKey = (PublicationId, RelayUrl, nostr::prelude::EventId);

fn retain_delivery_outcome(
    outcomes: &mut BTreeMap<DeliveryKey, Arc<RelaySendState>>,
    key: DeliveryKey,
    state: Arc<RelaySendState>,
    #[cfg(test)] probe: Option<&DeliveryAttachmentProbe>,
) {
    // Releasing a withdrawn claim is not a new relay outcome and cannot
    // overwrite the durable result that caused the withdrawal.
    if matches!(state.phase, RelaySendPhase::Ended(RelaySendEnd::Released)) {
        return;
    }
    #[cfg(test)]
    if let Some(probe) = probe {
        let _ = probe.retained.send(Arc::clone(&state));
    }
    outcomes.insert(key, state);
}

fn spawn_delivery_attachment<P: PublicationStore, S: EventStore, C: Clock>(
    publications: Publications<P, S, C>,
    relays: Relays,
    mut shutdown: watch::Receiver<bool>,
    assembly: Arc<AssemblyWork>,
    #[cfg(test)] mut probe: Option<DeliveryAttachmentProbe>,
) {
    let mut changed = publications.subscribe_changes();
    let tasks = assembly.tasks.clone();
    let task = assembly.track(async move {
        let mut active = BTreeMap::<DeliveryKey, (RelaySend, tokio::task::AbortHandle)>::new();
        let mut releasing =
            BTreeMap::<DeliveryKey, (Live<RelaySendState>, tokio::task::AbortHandle)>::new();
        let mut outcomes = BTreeMap::<_, Arc<RelaySendState>>::new();
        let mut observers = tokio::task::JoinSet::new();
        let (relay_changed, mut relay_changes) = watch::channel(());
        loop {
            if *shutdown.borrow() {
                return;
            }
            let current = publications.current();
            let wanted: BTreeSet<_> = current
                .send_demand()
                .into_iter()
                .map(|demand| {
                    (
                        demand.publication_id(),
                        demand.relay().clone(),
                        demand.event().id,
                    )
                })
                .collect();
            let mut withdrawn = Vec::new();
            for (key, (send, _)) in &active {
                let state = send.snapshot();
                let terminal = matches!(
                    state.phase,
                    RelaySendPhase::Accepted { .. }
                        | RelaySendPhase::Refused { .. }
                        | RelaySendPhase::Ended(_)
                );
                #[cfg(test)]
                if !terminal
                    && !wanted.contains(key)
                    && let Some((checked, resume)) =
                        probe.as_mut().and_then(|probe| probe.withdrawal.take())
                {
                    let _ = checked.send(send.clone());
                    let _ = resume.recv();
                }
                if terminal || !wanted.contains(key) {
                    withdrawn.push(key.clone());
                }
            }
            for key in withdrawn {
                let (send, observer) = active.remove(&key).expect("selected active delivery");
                // The same value remains observable after its demand is gone.
                // A terminal transition between our check and release is not lost.
                releasing.insert(key, (send.release(), observer));
            }
            releasing.retain(|key, (state, observer)| {
                if state.is_closed() {
                    retain_delivery_outcome(
                        &mut outcomes,
                        key.clone(),
                        state.snapshot(),
                        #[cfg(test)]
                        probe.as_ref(),
                    );
                    observer.abort();
                    false
                } else {
                    true
                }
            });

            if !matches!(current.condition(), PublicationsCondition::Running) {
                observers.abort_all();
                // Failure is permanent: no task keeps domain/store owners alive
                // merely to retry an impossible durable recording. Already
                // captured facts outlive active work until assembly shutdown.
                drop(publications);
                drop(relays);
                drop(changed);
                drop(current);
                while observers.join_next().await.is_some() {}
                for (key, (mut state, _)) in releasing {
                    while !state.is_closed() {
                        tokio::select! {
                            _ = state.changed() => {},
                            _ = shutdown.changed() => return,
                        }
                    }
                    retain_delivery_outcome(
                        &mut outcomes,
                        key,
                        state.snapshot(),
                        #[cfg(test)]
                        probe.as_ref(),
                    );
                }
                if !outcomes.is_empty() {
                    while !*shutdown.borrow() {
                        if shutdown.changed().await.is_err() {
                            break;
                        }
                    }
                }
                drop(outcomes);
                return;
            }

            outcomes.retain(|(publication, relay, event), state| {
                let delivery = match state.phase {
                    RelaySendPhase::Accepted { .. } => DeliveryState::Accepted,
                    RelaySendPhase::Refused { .. } => DeliveryState::Refused,
                    RelaySendPhase::Ended(_) => DeliveryState::Stopped,
                    _ => unreachable!("only terminal relay facts are retained"),
                };
                publications
                    .record_delivery(*publication, relay.clone(), *event, delivery)
                    .is_err()
            });

            // Recording can remove demand or fail its owner. Never admit work
            // from the level captured before those transitions.
            let current = publications.current();
            if !matches!(current.condition(), PublicationsCondition::Running) {
                continue;
            }
            for demand in current.send_demand() {
                let key = (
                    demand.publication_id(),
                    demand.relay().clone(),
                    demand.event().id,
                );
                if active.contains_key(&key)
                    || releasing.contains_key(&key)
                    || outcomes.contains_key(&key)
                {
                    continue;
                }
                let send = relays.send(demand.relay().clone(), demand.event().clone());
                let mut changes = send.live().changes(); // Wake-only, no demand retention.
                let signal = relay_changed.clone();
                #[cfg(test)]
                let observer_drop = probe
                    .as_ref()
                    .map(|probe| DeliveryObserverDrop(probe.observer_stopped.clone()));
                let observer = observers.spawn(tasks.track_future(async move {
                    #[cfg(test)]
                    let _observer_drop = observer_drop;
                    loop {
                        signal.send_replace(());
                        if changes.changed().await.is_err() {
                            return;
                        }
                    }
                }));
                active.insert(key, (send, observer));
            }
            tokio::select! {
                update = changed.changed() => if update.is_err() { return; },
                _ = relay_changes.changed() => {},
                _ = observers.join_next(), if !observers.is_empty() => {},
                _ = shutdown.changed() => return,
            }
        }
    });
    if let Some(task) = task {
        tokio::spawn(task);
    }
}

pub struct ActingAs<'a, P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    fava: &'a Fava<P, S, C>,
    account: PublicKey,
}
impl<P: PublicationStore, S: EventStore, C: Clock> ActingAs<'_, P, S, C> {
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.fava.accounts.sign(event, Some(self.account))
    }
    pub fn publish(
        &self,
        publication: impl Into<PublicationInput>,
    ) -> Result<Publication<P, S, C>, PublishError> {
        let publication = publication.into();
        validate_app_publication(&publication)?;
        self.fava
            .publications
            .publish_as(publication, Some(self.account))
    }
    pub fn to(&self, relays: impl IntoIterator<Item = RelayUrl>) -> WriteAt<'_, P, S, C> {
        WriteAt {
            fava: self.fava,
            relays: WriteRelays::to(relays),
            account: Some(self.account),
        }
    }
}

pub struct WriteAt<'a, P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    fava: &'a Fava<P, S, C>,
    relays: WriteRelays,
    account: Option<PublicKey>,
}
impl<P: PublicationStore, S: EventStore, C: Clock> WriteAt<'_, P, S, C> {
    pub fn publish(
        &self,
        publication: impl Into<PublicationInput>,
    ) -> Result<Publication<P, S, C>, PublishError> {
        let publication = publication.into();
        let publication = match publication.event().clone() {
            fava_publications::EventInput::Builder(event) => {
                PublicationInput::builder(event, self.relays.clone())
            }
            fava_publications::EventInput::Signed(event) => {
                PublicationInput::signed(event, self.relays.clone())
            }
        };
        validate_app_publication(&publication)?;
        self.fava.publications.publish_as(publication, self.account)
    }
}

fn validate_app_publication(publication: &PublicationInput) -> Result<(), PublishError> {
    if matches!(publication.write_relays(), WriteRelays::To(relays) if relays.is_empty()) {
        Err(PublishError::EmptyDestinations)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_store_memory::MemoryEventStore;
    use fava_publications::{
        DeliveryState, MemoryPublicationStore, PublicationStore, PublicationStoreState,
        PublicationsCondition, StoreCommit, StoreFailure,
    };
    use fava_queries::{InitialResponse, Query};
    use fava_relays::{Decline, InboundFrame, OutboundFrame, channel_transport::ChannelTransport};
    use fava_router_fallback::Fallback;
    use fava_router_outbox::Outbox;
    use fava_routing::{RouteContribution, Router};
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag};
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn assembly_exposes_retained_read_send_and_document_operations() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        let relay: RelayUrl = "wss://relay.example".parse().unwrap();
        let read = fava.relay_read(relay.clone(), [Filter::new()]);
        let send = fava.relay_send(
            relay.clone(),
            EventBuilder::new(Kind::TextNote, "handoff")
                .finalize(&Keys::generate())
                .unwrap(),
        );
        let document = fava.relay_document(relay);
        assert_ne!(read.id(), send.id());
        assert_ne!(read.id(), document.id());
        assert_eq!(
            fixture.connects.recv().await.unwrap().relay.as_str(),
            "wss://relay.example"
        );
        assert_eq!(
            fixture.connects.recv().await.unwrap().relay.as_str(),
            "wss://relay.example"
        );
        assert_eq!(
            fixture.documents.recv().await.unwrap().relay.as_str(),
            "wss://relay.example"
        );
    }

    #[tokio::test]
    async fn ordinary_explicit_publish_and_subscribe_need_no_relay_driver() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        let relay: RelayUrl = "wss://relay.example".parse().unwrap();

        let subscription = fava
            .subscribe(Query::only_from(
                [Filter::new().kind(Kind::TextNote)],
                [relay.clone()],
            ))
            .unwrap();
        let mut read_connection =
            tokio::time::timeout(std::time::Duration::from_secs(1), fixture.connects.recv())
                .await
                .expect("subscription did not open a read")
                .unwrap()
                .succeed();
        let read_write = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            read_connection.writes.recv(),
        )
        .await
        .expect("read did not request a socket write")
        .unwrap();
        let subscription_id = match &read_write.frame {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id.clone(),
            other => panic!("expected REQ, got {other:?}"),
        };
        read_write.complete();
        read_connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        for _ in 0..20 {
            if subscription
                .snapshot()
                .accepted()
                .sources()
                .iter()
                .any(|source| {
                    matches!(source.initial_response(), InitialResponse::Processed { .. })
                })
            {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(
            subscription
                .snapshot()
                .accepted()
                .sources()
                .iter()
                .any(|source| matches!(
                    source.initial_response(),
                    InitialResponse::Processed { .. }
                ))
        );

        let event = EventBuilder::new(Kind::TextNote, "ordinary explicit publish")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava.to([relay]).publish(event.clone()).unwrap();
        let mut send_connection =
            tokio::time::timeout(std::time::Duration::from_secs(1), fixture.connects.recv())
                .await
                .expect("publication did not open a send")
                .unwrap()
                .succeed();
        let send_write = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            send_connection.writes.recv(),
        )
        .await
        .expect("send did not request a socket write")
        .unwrap();
        assert!(
            matches!(&send_write.frame, OutboundFrame::Event { event: written } if written.id == event.id)
        );
        send_write.complete();
        send_connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            }))
            .await
            .unwrap();
        let mut changes = publication.subscribe_changes();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if publication
                    .current()
                    .unwrap()
                    .deliveries()
                    .any(|delivery| delivery.state() == DeliveryState::Accepted)
                {
                    break;
                }
                changes.changed().await.unwrap();
            }
        })
        .await
        .expect("accepted relay outcome was not durably recorded");
    }

    struct CountingRouter {
        calls: Arc<AtomicUsize>,
        relay: RelayUrl,
    }

    impl Router for CountingRouter {
        type Input = Event;

        fn choose(
            &self,
            _: &RouteRequest,
            _: &[fava_queries::QueryResult<Event>],
        ) -> RouteContribution {
            self.calls.fetch_add(1, Ordering::SeqCst);
            RouteContribution::ordinary([fava_routing::DestinationProposal::new(
                self.relay.clone(),
                fava_routing::DestinationReason::App,
            )])
        }
    }

    #[tokio::test]
    async fn explicit_publication_bypasses_routing_and_empty_selection_stays_invalid() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, _fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        let calls = Arc::new(AtomicUsize::new(0));
        fava.subscriptions
            .install_routing(Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: "wss://implicit.example".parse().unwrap(),
            }));
        fava.publications
            .install_routing(Arc::new(PublicationRouting {
                subscriptions: fava.subscriptions.execution_clone(),
            }));

        let explicit: RelayUrl = "wss://explicit.example".parse().unwrap();
        let event = EventBuilder::new(Kind::TextNote, "explicit bypass")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava.to([explicit.clone()]).publish(event.clone()).unwrap();
        assert!(publication.route().is_none());
        assert_eq!(
            publication
                .current()
                .unwrap()
                .destinations()
                .next()
                .unwrap()
                .relay(),
            &explicit
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(matches!(
            fava.to([]).publish(event),
            Err(PublishError::EmptyDestinations)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn subscription_owned_route_changes_feed_durable_publication_acquisition() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, _fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events.clone(),
            publications,
            transport,
            Arc::new(Decline),
        );
        let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
        let fallback: RelayUrl = "wss://fallback.example".parse().unwrap();
        let ordinary: RelayUrl = "wss://ordinary.example".parse().unwrap();
        fava.subscriptions.install_routing(
            Routers::new()
                .with(Outbox::new([indexer.clone()]))
                .with(Fallback::new([fallback.clone()])),
        );
        fava.publications
            .install_routing(Arc::new(PublicationRouting {
                subscriptions: fava.subscriptions.execution_clone(),
            }));

        let author = Keys::generate();
        let publication = fava
            .publish(
                EventBuilder::new(Kind::TextNote, "staged route")
                    .finalize(&author)
                    .unwrap(),
            )
            .unwrap();
        let retained_route = publication
            .route()
            .expect("routed publication retains route");
        assert_eq!(
            retained_route
                .snapshot()
                .destinations()
                .first()
                .unwrap()
                .relay(),
            &fallback
        );
        assert!(
            publication
                .current()
                .unwrap()
                .destinations()
                .any(|destination| destination.relay() == &fallback)
        );

        let ordinary_url = ordinary.to_string();
        events
            .accept(
                EventBuilder::new(Kind::RelayList, "")
                    .tag(Tag::parse(["r", ordinary_url.as_str(), "write"]).unwrap())
                    .finalize(&author)
                    .unwrap(),
                Some(indexer),
            )
            .unwrap();

        let mut route_changes = retained_route.live();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let current = retained_route.snapshot();
                if current
                    .destinations()
                    .first()
                    .map(|destination| destination.relay())
                    == Some(&ordinary)
                {
                    assert_eq!(
                        current.destinations().first().unwrap().reasons(),
                        BTreeSet::from([DestinationReason::Outbox])
                    );
                    break;
                }
                route_changes.changed().await.unwrap();
            }
        })
        .await
        .expect("publication adapter exposed the changed selected route");

        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let current = publication.current().unwrap();
                let relays = current
                    .destinations()
                    .map(|destination| destination.relay().clone())
                    .collect::<BTreeSet<_>>();
                if relays == BTreeSet::from([fallback.clone(), ordinary.clone()]) {
                    break;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("durable publication acquired the later route without dropping fallback history");
    }

    #[derive(Clone)]
    struct FailThirdCommit {
        durable: MemoryPublicationStore,
        attempted: MemoryPublicationStore,
        commits: Arc<AtomicUsize>,
    }
    impl PublicationStore for FailThirdCommit {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.durable.read()
        }
        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            if self.commits.fetch_add(1, Ordering::SeqCst) + 1 == 3 {
                assert_eq!(self.attempted.commit(next), StoreCommit::Committed);
                StoreCommit::Aborted
            } else {
                self.durable.commit(next)
            }
        }
    }

    #[derive(Clone)]
    struct ObservedPublicationStore {
        inner: MemoryPublicationStore,
        _lifetime: Arc<tokio::sync::oneshot::Sender<()>>,
    }
    impl PublicationStore for ObservedPublicationStore {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.inner.read()
        }
        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            self.inner.commit(next)
        }
    }

    #[derive(Clone)]
    struct ObservedEventStore {
        inner: MemoryEventStore,
        _lifetime: Arc<tokio::sync::oneshot::Sender<()>>,
    }
    impl EventStore for ObservedEventStore {
        type Error = <MemoryEventStore as EventStore>::Error;
        fn read(&self) -> Result<fava_events::EventsSnapshot, Self::Error> {
            self.inner.read()
        }
        fn transact<T>(
            &self,
            decide: impl FnOnce(&fava_events::EventsSnapshot) -> fava_events::EventStoreDecision<T>,
        ) -> Result<T, fava_events::EventStoreTransactionError<Self::Error>> {
            self.inner.transact(decide)
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn accepted_between_withdrawal_check_and_release_is_retained_without_active_work() {
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            let accounts = Accounts::new();
            let (event_lifetime, events_released) = tokio::sync::oneshot::channel();
            let events = Events::new(ObservedEventStore {
                inner: MemoryEventStore::new(),
                _lifetime: Arc::new(event_lifetime),
            }).unwrap();
            let store = MemoryPublicationStore::new();
            let (publication_lifetime, publications_released) = tokio::sync::oneshot::channel();
            let publications = Publications::new(
                ObservedPublicationStore {
                    inner: store.clone(),
                    _lifetime: Arc::new(publication_lifetime),
                },
                accounts,
                events.clone(),
            ).unwrap();
            let (transport, mut fixture) = ChannelTransport::new();
            let assembly = AssemblyWork::new();
            let relays = Relays::new(transport, Arc::new(EventsAccess(events, assembly.clone())));
            let relay: RelayUrl = "wss://relay.example".parse().unwrap();
            let neighbor = relays.read(relay.clone(), [Filter::new().kind(Kind::Metadata)]);
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let req = connection.writes.recv().await.unwrap();
            let subscription_id = match &req.frame {
                OutboundFrame::Req { subscription_id, .. } => subscription_id.clone(),
                frame => panic!("expected neighbor REQ, got {frame:?}"),
            };
            req.complete();
            let (shutdown, stopping) = watch::channel(false);
            let (checked, at_check) = tokio::sync::oneshot::channel();
            let (resume, after_check) = std::sync::mpsc::channel();
            let (retained, mut terminal_facts) = tokio::sync::mpsc::unbounded_channel();
            let (observer_stopped, mut observer_stops) = tokio::sync::mpsc::unbounded_channel();
            spawn_delivery_attachment(
                publications.clone(),
                relays.clone(),
                stopping,
                assembly,
                Some(DeliveryAttachmentProbe {
                    withdrawal: Some((checked, after_check)),
                    retained,
                    observer_stopped,
                }),
            );
            let event = EventBuilder::new(Kind::TextNote, "ACK at withdrawal boundary")
                .finalize(&Keys::generate())
                .unwrap();
            let publication = publications
                .publish(PublicationInput::signed(
                    event.clone(),
                    WriteRelays::to([relay.clone()]),
                ))
                .unwrap();
            let id = publication.id();
            drop(publication);
            let write = connection.writes.recv().await.unwrap();
            assert!(matches!(&write.frame, OutboundFrame::Event { event: written } if written.id == event.id));
            write.complete();
            assert!(fixture.connects.try_recv().is_err());

            store.push_outcome(StoreCommit::Aborted);
            assert!(
                publications
                    .record_delivery(id, relay.clone(), event.id, DeliveryState::Stopped)
                    .is_err()
            );
            let observed_send = at_check.await.unwrap();
            assert!(!matches!(
                observed_send.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
            let mut live = observed_send.live();
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: event.id,
                    accepted: true,
                    message: Some("accepted during withdrawal".into()),
                }))
                .await
                .unwrap();
            while !live.is_closed() {
                let _ = live.changed().await;
            }
            assert!(matches!(
                observed_send.snapshot().phase,
                RelaySendPhase::Accepted { .. }
            ));
            drop(live);
            drop(observed_send);
            resume.send(()).unwrap();

            let retained = terminal_facts
                .recv()
                .await
                .expect("installed ACK was lost at claim release");
            assert_eq!(retained.event_id, event.id);
            assert_eq!(retained.relay, relay);
            assert_eq!(
                retained.phase,
                RelaySendPhase::Accepted {
                    message: Some("accepted during withdrawal".into()),
                }
            );
            assert!(matches!(connection.closed.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty)));
            let mut read_changes = neighbor.live();
            connection.incoming.send(Ok(InboundFrame::Eose { subscription_id })).await.unwrap();
            while neighbor.snapshot().processed_initial_response.is_none() {
                read_changes.changed().await.unwrap();
            }
            let durable = publications.current();
            assert!(matches!(
                durable.condition(),
                PublicationsCondition::Failed(_)
            ));
            assert!(durable.send_demand().is_empty());
            assert_eq!(
                durable
                    .publication(id)
                    .unwrap()
                    .deliveries()
                    .next()
                    .unwrap()
                    .state(),
                DeliveryState::Waiting
            );
            assert!(fixture.connects.try_recv().is_err());
            drop(publications);
            observer_stops.recv().await.expect("withdrawn delivery observer was not torn down");
            assert!(publications_released.await.is_err(), "unexpected store witness value");
            drop(read_changes);
            drop(neighbor);
            connection.closed.await.unwrap();
            drop(relays);
            assert!(events_released.await.is_err(), "unexpected store witness value");
            // Only immutable terminal facts remain until assembly shutdown.
            assert!(matches!(terminal_facts.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty)));
            shutdown.send_replace(true);
            assert!(terminal_facts.recv().await.is_none());
        })
        .await
        .expect("withdrawal race did not reach a bounded terminal handoff");
    }

    #[tokio::test]
    async fn publication_failure_withdraws_a_held_send_without_stopping_unrelated_read() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let store = MemoryPublicationStore::new();
        let publications =
            Publications::new(store.clone(), accounts.clone(), events.clone()).unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications.clone(),
            transport,
            Arc::new(Decline),
        );
        let relay: RelayUrl = "wss://relay.example".parse().unwrap();
        let read = fava.relay_read(relay.clone(), [Filter::new().kind(Kind::Metadata)]);
        let mut read_connection = fixture.connects.recv().await.unwrap().succeed();
        let read_write = read_connection.writes.recv().await.unwrap();
        let subscription_id = match &read_write.frame {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id.clone(),
            other => panic!("expected REQ, got {other:?}"),
        };
        read_write.complete();

        let event = EventBuilder::new(Kind::TextNote, "withdraw while writing")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava.to([relay.clone()]).publish(event.clone()).unwrap();
        let id = publication.id();
        drop(publication); // UI lifetime does not withdraw the durable demand.
        let mut send_connection = fixture.connects.recv().await.unwrap().succeed();
        let held_write = send_connection.writes.recv().await.unwrap();
        assert!(matches!(
            &held_write.frame,
            OutboundFrame::Event { event: written } if written.id == event.id
        ));

        store.push_outcome(StoreCommit::Aborted);
        assert!(
            publications
                .record_delivery(id, relay.clone(), event.id, DeliveryState::Stopped)
                .is_err()
        );
        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Failed(_)
        ));
        assert!(publications.current().send_demand().is_empty());
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            &mut send_connection.closed,
        )
        .await
        .expect("withdrawn publication demand retained its send connection")
        .unwrap();
        held_write.complete(); // Late write completion cannot recreate demand.

        let mut read_changes = read.live();
        read_connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while read.snapshot().processed_initial_response.is_none() {
                read_changes.changed().await.unwrap();
            }
        })
        .await
        .expect("publication withdrawal stopped an unrelated read");
        assert!(read_connection.closed.try_recv().is_err());
        let state = publications.current();
        let delivery = state.publication(id).unwrap().deliveries().next().unwrap();
        assert_eq!(delivery.event_id(), event.id);
        assert_eq!(delivery.relay(), &relay);
        assert_eq!(delivery.state(), DeliveryState::Waiting);
        assert!(fixture.connects.try_recv().is_err());
    }

    #[tokio::test]
    async fn recorded_delivery_withdraws_active_send_while_publications_remains_running() {
        for recorded in [
            DeliveryState::Stopped,
            DeliveryState::Accepted,
            DeliveryState::Refused,
        ] {
            let accounts = Accounts::new();
            let events = Events::new(MemoryEventStore::new()).unwrap();
            let publications = Publications::new(
                MemoryPublicationStore::new(),
                accounts.clone(),
                events.clone(),
            )
            .unwrap();
            let (transport, mut fixture) = ChannelTransport::new();
            let fava = Fava::with_transport_and_authentication(
                accounts,
                events,
                publications.clone(),
                transport,
                Arc::new(Decline),
            );
            let relay: RelayUrl = "wss://relay.example".parse().unwrap();
            let event = EventBuilder::new(Kind::TextNote, "already settled elsewhere")
                .finalize(&Keys::generate())
                .unwrap();
            let publication = fava.to([relay.clone()]).publish(event.clone()).unwrap();
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let held_write = connection.writes.recv().await.unwrap();
            publications
                .record_delivery(publication.id(), relay, event.id, recorded)
                .unwrap();
            assert_eq!(
                publications.current().condition(),
                &PublicationsCondition::Running
            );
            assert!(publications.current().send_demand().is_empty());
            tokio::time::timeout(std::time::Duration::from_secs(1), &mut connection.closed)
                .await
                .expect("settled delivery retained active relay work")
                .unwrap();
            held_write.complete();
            assert_eq!(
                publication
                    .current()
                    .unwrap()
                    .deliveries()
                    .next()
                    .unwrap()
                    .state(),
                recorded
            );
            assert!(fixture.connects.try_recv().is_err());
        }
    }

    #[tokio::test]
    async fn ack_survives_failed_delivery_record_without_resend_or_false_nonacceptance() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let store = FailThirdCommit {
            durable: MemoryPublicationStore::new(),
            attempted: MemoryPublicationStore::new(),
            commits: Arc::new(AtomicUsize::new(0)),
        };
        let attempted = store.attempted.clone();
        let publications = Publications::new(store, accounts.clone(), events.clone()).unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        let relay: RelayUrl = "wss://relay.example".parse().unwrap();
        let event = EventBuilder::new(Kind::TextNote, "record failure")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava.to([relay.clone()]).publish(event.clone()).unwrap();
        let id = publication.id();
        drop(publication); // transient observation is unrelated to durable intent
        let mut connection =
            tokio::time::timeout(std::time::Duration::from_secs(1), fixture.connects.recv())
                .await
                .unwrap()
                .unwrap()
                .succeed();
        connection.writes.recv().await.unwrap().complete();
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            }))
            .await
            .unwrap();
        let publications = fava.publications();
        let mut changes = publications.subscribe_changes();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !matches!(
                publications.current().condition(),
                PublicationsCondition::Failed(_)
            ) {
                changes.changed().await.unwrap();
            }
        })
        .await
        .expect("delivery recording failure was not surfaced");
        tokio::time::timeout(std::time::Duration::from_secs(1), &mut connection.closed)
            .await
            .expect("terminal fact retention kept its send connection alive")
            .unwrap();
        // Inspect the actual rejected commit through the public store/owner
        // boundary, independently of the durable state that remained Waiting.
        let attempted = Publications::new(attempted, fava.accounts(), fava.events().clone())
            .unwrap()
            .current();
        let attempted_delivery = attempted
            .publication(id)
            .unwrap()
            .deliveries()
            .next()
            .unwrap();
        assert_eq!(attempted_delivery.event_id(), event.id);
        assert_eq!(attempted_delivery.relay(), &relay);
        assert_eq!(attempted_delivery.state(), DeliveryState::Accepted);
        let durable = publications.current();
        let delivery = durable
            .publication(id)
            .unwrap()
            .deliveries()
            .next()
            .unwrap();
        assert_eq!(delivery.state(), DeliveryState::Waiting);
        assert_eq!(delivery.event_id(), event.id);
        assert_eq!(delivery.relay(), &relay);
        assert!(
            fixture.connects.try_recv().is_err(),
            "failed recording started a new send"
        );
        fava.shutdown().await;
        assert_eq!(
            publications
                .current()
                .publication(id)
                .unwrap()
                .deliveries()
                .next()
                .unwrap()
                .state(),
            DeliveryState::Waiting
        );
    }
}
