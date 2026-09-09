//! Thin production assembly for autonomous Fava domain owners.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_accounts::{AccountError, Accounts, AccountsSnapshot, SignError, Signer};
use fava_events::{AcceptanceError, Clock, EventRecord, EventStore, Events, RelayUrl, SystemClock};
use fava_publications::{
    DeliveryState, EventBuilderExt, Publication, PublicationId, PublicationInput,
    PublicationRoutes, PublicationStore, Publications, PublishError, RoutedPublicationDescription,
    WriteRelays,
};
use fava_queries::Query;
use fava_relays::{
    AuthenticationPolicy, AuthenticationSigner, BoxFuture, Decline, EventAcceptance, EventAcceptor,
    RelayDocumentRead, RelayRead, RelaySend, RelaySendPhase, Relays, Transport,
};
#[cfg(test)]
use fava_routing::DestinationReason;
use fava_routing::{Route, RouteRequest, Routers};
use fava_subscriptions::{Subscription, Subscriptions};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, Tag};
use tokio::sync::watch;

struct EventsAccess<S: EventStore, C: Clock>(Events<S, C>);

impl<S: EventStore, C: Clock> EventAcceptor for EventsAccess<S, C> {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
        let events = self.0.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || match events.accept(event, Some(relay)) {
                Ok(_) => EventAcceptance::Accepted,
                Err(AcceptanceError::BadId) => EventAcceptance::Invalid("invalid event id".into()),
                Err(AcceptanceError::BadSignature) => {
                    EventAcceptance::Invalid("invalid event signature".into())
                }
                Err(AcceptanceError::Indeterminate(_)) => {
                    EventAcceptance::Indeterminate("Events commit outcome is indeterminate".into())
                }
                Err(AcceptanceError::Store(_)) => {
                    EventAcceptance::Failed("Events store rejected acceptance".into())
                }
                Err(AcceptanceError::ExpiryBlocked) => {
                    EventAcceptance::Failed("Events expiry recovery is blocked".into())
                }
            })
            .await
            .unwrap_or_else(|error| {
                EventAcceptance::Failed(format!("Events acceptance task failed: {error}"))
            })
        })
    }
}

struct AccountsAuthenticationSigner(Accounts);

impl AuthenticationSigner for AccountsAuthenticationSigner {
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>> {
        let accounts = self.0.clone();
        Box::pin(async move {
            let mut availability = accounts.live();
            while !accounts.can_sign_as(account) {
                availability
                    .changed()
                    .await
                    .map_err(|_| "Accounts closed before signer became available".to_string())?;
            }
            tokio::task::spawn_blocking(move || {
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
        })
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
}

impl<P: PublicationStore, S: EventStore, C: Clock> Drop for Fava<P, S, C> {
    fn drop(&mut self) {
        self.assembly_shutdown.send_replace(true);
        self.relays.shutdown();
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
        Self::with_transport_and_authentication(
            accounts,
            events,
            publications,
            Arc::new(WebSocketTransport::new()),
            Arc::new(Decline),
        )
    }

    /// Assembly seam used by platform transports and deterministic fixtures.
    pub fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self {
        let relays = Relays::with_authentication(
            transport,
            Arc::new(EventsAccess(events.clone())),
            policy,
            Arc::new(AccountsAuthenticationSigner(accounts.clone())),
        );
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
        );
        Self {
            accounts,
            events,
            subscriptions,
            publications,
            relays,
            assembly_shutdown,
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
    pub fn shutdown(&self) {
        self.assembly_shutdown.send_replace(true);
        self.relays.shutdown();
    }
}

fn start_delivery_attachment<P: PublicationStore, S: EventStore, C: Clock>(
    publications: Publications<P, S, C>,
    relays: Relays,
    mut shutdown: watch::Receiver<bool>,
) {
    let retained = Arc::new(Mutex::new(BTreeMap::<
        (PublicationId, RelayUrl),
        fava_relays::OperationId,
    >::new()));
    let mut changed = publications.subscribe_changes();
    tokio::spawn(async move {
        loop {
            let demand = publications.current().send_demand();
            for demand in demand {
                let key = (demand.publication_id(), demand.relay().clone());
                let mut registrations = retained.lock().expect("delivery attachment poisoned");
                if registrations.contains_key(&key) {
                    continue;
                }
                let send = relays.send(demand.relay().clone(), demand.event().clone());
                registrations.insert(key.clone(), send.id());
                drop(registrations);
                let delivery_publications = publications.clone();
                let delivery_retained = Arc::clone(&retained);
                let mut delivery_shutdown = shutdown.clone();
                tokio::spawn(async move {
                    let mut live = send.live();
                    let state = loop {
                        let state = send.snapshot();
                        if matches!(
                            state.phase,
                            RelaySendPhase::Accepted { .. }
                                | RelaySendPhase::Refused { .. }
                                | RelaySendPhase::Ended(_)
                        ) {
                            break state;
                        }
                        tokio::select! {
                            changed = live.changed() => if changed.is_err() { break send.snapshot(); },
                            _ = delivery_shutdown.changed() => return,
                        }
                    };
                    let delivery = match state.phase {
                        RelaySendPhase::Accepted { .. } => DeliveryState::Accepted,
                        RelaySendPhase::Refused { .. } => DeliveryState::Refused,
                        RelaySendPhase::Ended(_) => DeliveryState::Stopped,
                        _ => return,
                    };
                    let mut publication_changes = delivery_publications.subscribe_changes();
                    loop {
                        if delivery_publications
                            .record_delivery(key.0, key.1.clone(), state.event_id, delivery)
                            .is_ok()
                        {
                            delivery_retained
                                .lock()
                                .expect("delivery attachment poisoned")
                                .remove(&key);
                            return;
                        }
                        tokio::select! {
                            changed = publication_changes.changed() => if changed.is_err() { return; },
                            _ = delivery_shutdown.changed() => return,
                        }
                    }
                });
            }
            tokio::select! {
                update = changed.changed() => if update.is_err() { return; },
                _ = shutdown.changed() => return,
            }
        }
    });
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
    use fava_relays::{InboundFrame, OutboundFrame, channel_transport::ChannelTransport};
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
        commits: Arc<AtomicUsize>,
    }
    impl PublicationStore for FailThirdCommit {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.durable.read()
        }
        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            if self.commits.fetch_add(1, Ordering::SeqCst) + 1 == 3 {
                StoreCommit::Aborted
            } else {
                self.durable.commit(next)
            }
        }
    }

    #[tokio::test]
    async fn ack_survives_failed_delivery_record_without_resend_or_false_nonacceptance() {
        let accounts = Accounts::new();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let store = FailThirdCommit {
            durable: MemoryPublicationStore::new(),
            commits: Arc::new(AtomicUsize::new(0)),
        };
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
        let publication = fava.to([relay]).publish(event.clone()).unwrap();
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
        let durable = publications.current();
        let delivery = durable
            .publication(id)
            .unwrap()
            .deliveries()
            .next()
            .unwrap();
        assert_eq!(delivery.state(), DeliveryState::Waiting);
        assert!(
            fixture.connects.try_recv().is_err(),
            "failed recording started a new send"
        );
        fava.shutdown();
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
