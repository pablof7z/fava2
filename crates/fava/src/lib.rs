//! Thin production assembly for autonomous Fava domain owners.

use std::future::Future;
use std::sync::Arc;

use fava_accounts::{AccountError, Accounts, AccountsSnapshot, SignError, Signer};
use fava_events::{AcceptanceError, Clock, EventRecord, EventStore, Events, RelayUrl, SystemClock};
use fava_publications::{
    Publication, PublicationId, PublicationInput, PublicationStore, Publications, PublishError,
    WriteRelays,
};
use fava_queries::Query;
use fava_relays::{
    AuthenticationPolicy, RelayDocumentRead, RelayRead, RelaySend, Relays, Transport,
};
use fava_routing::{InstallError, Routers, Routing};
use fava_subscriptions::{Subscription, Subscriptions};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{Event, EventBuilder, Filter, PublicKey};

/// Assembly and delegation only; each domain owner retains its own truth.
pub struct Fava<P: PublicationStore, S: EventStore, C: Clock = SystemClock> {
    accounts: Accounts,
    events: Events<S, C>,
    subscriptions: Subscriptions<S, C>,
    publications: Publications<P, S, C>,
    relays: Relays,
    routing: Routing,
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
        let relays = Relays::with_events(Arc::new(WebSocketTransport::new()), events.clone());
        Self::assemble(accounts, events, publications, relays)
    }

    /// Assembly seam used by platform transports and deterministic fixtures.
    pub fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self {
        let relays = Relays::with_events_and_authentication(
            transport,
            events.clone(),
            policy,
            accounts.clone(),
        );
        Self::assemble(accounts, events, publications, relays)
    }

    fn assemble(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        relays: Relays,
    ) -> Self {
        let routing = Routing::new();
        let subscriptions = Subscriptions::with_routing(
            events.clone(),
            publications.clone(),
            relays.clone(),
            routing.clone(),
        );
        publications.install_relays(relays.clone());
        publications.install_routing(routing.clone());
        Self {
            accounts,
            events,
            subscriptions,
            publications,
            relays,
            routing,
        }
    }

    pub fn with_routing(
        accounts: Accounts,
        events: Events<S, C>,
        publications: Publications<P, S, C>,
        routers: Routers,
    ) -> Self {
        let fava = Self::new(accounts, events, publications);
        fava.install_routers(routers)
            .expect("fresh Fava routing engine is installable once");
        fava
    }

    /// Installs the application's routers once, after routers that need weak
    /// access to this owner's Subscriptions have been constructed.
    pub fn install_routers(&self, routers: Routers) -> Result<(), InstallError> {
        self.routing.install(routers)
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
        let subscriptions = self.subscriptions.shutdown();
        let publications = self.publications.shutdown();
        let relays = self.relays.shutdown();
        let routing = self.routing.shutdown();
        let accounts = self.accounts.shutdown();
        let events = self.events.shutdown();
        async move {
            tokio::join!(
                subscriptions,
                publications,
                relays,
                routing,
                accounts,
                events
            );
        }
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
    use fava_routing::{RoutePortion, Router, RouterOutput};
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
        let mut read_changes = subscription.live();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if read_changes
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
                read_changes.changed().await.unwrap();
            }
        })
        .await
        .expect("read response was not processed");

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
        fn request(&self, _: &RoutePortion) -> fava_live::Live<RouterOutput> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            RouterOutput::fixed([self.relay.clone()])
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
        fava.install_routers(Routers::new().with(CountingRouter {
            calls: Arc::clone(&calls),
            relay: "wss://implicit.example".parse().unwrap(),
        }))
        .unwrap();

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
    async fn engine_owned_route_changes_feed_durable_publication_acquisition() {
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
            events.clone(),
            publications,
            transport,
            Arc::new(Decline),
        );
        let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
        let fallback: RelayUrl = "wss://fallback.example".parse().unwrap();
        let ordinary: RelayUrl = "wss://ordinary.example".parse().unwrap();
        fava.install_routers(
            Routers::new()
                .with(Outbox::new(fava.subscriptions(), [indexer.clone()]))
                .fallback(Fallback::new([fallback.clone()])),
        )
        .unwrap();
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
        assert!(
            retained_route.snapshot().destinations().is_empty(),
            "publication fallback waits for successful ordinary discovery"
        );
        assert_eq!(publication.current().unwrap().destinations().count(), 0);
        let connect = fixture.connects.recv().await.unwrap();
        assert_eq!(connect.relay, indexer);
        let mut discovery = connect.succeed();
        let request = discovery.writes.recv().await.unwrap();
        let subscription_id = match &request.frame {
            OutboundFrame::Req {
                subscription_id,
                filters,
            } => {
                assert_eq!(
                    filters,
                    &[Filter::new()
                        .kind(Kind::RelayList)
                        .author(author.public_key())]
                );
                subscription_id.clone()
            }
            frame => panic!("expected relay-list discovery, got {frame:?}"),
        };
        request.complete();
        discovery
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if publication
                    .current()
                    .unwrap()
                    .destinations()
                    .any(|destination| destination.relay() == &fallback)
                {
                    break;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("successful empty discovery enables durable fallback");
        events
            .accept(
                EventBuilder::new(Kind::RelayList, "")
                    .tag(Tag::parse(["r", ordinary.as_str(), "write"]).unwrap())
                    .finalize(&author)
                    .unwrap(),
                Some(indexer),
            )
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let selected = publication
                    .current()
                    .unwrap()
                    .destinations()
                    .map(|destination| destination.relay().clone())
                    .collect::<BTreeSet<_>>();
                if selected == BTreeSet::from([fallback.clone(), ordinary.clone()]) {
                    break;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("durable publication retains fallback alongside late ordinary destination");
        assert_eq!(
            retained_route
                .snapshot()
                .destinations()
                .iter()
                .map(|destination| destination.relay().clone())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([fallback, ordinary])
        );
        fava.shutdown().await;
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

        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "durable admission became indeterminate",
        )));
        let another = EventBuilder::new(Kind::TextNote, "failed durable admission")
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            fava.to([relay.clone()]).publish(another),
            Err(PublishError::Indeterminate { .. })
        ));
        assert!(matches!(
            publications.current().condition(),
            PublicationsCondition::Failed(_)
        ));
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
    async fn actual_relay_outcomes_finish_publication_demand_without_state_assignment() {
        for outcome in [
            DeliveryState::Accepted,
            DeliveryState::Refused,
            DeliveryState::Stopped,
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
                publications,
                transport,
                Arc::new(Decline),
            );
            let relay: RelayUrl = "wss://relay.example".parse().unwrap();
            let event = EventBuilder::new(Kind::TextNote, "ordinary relay result")
                .finalize(&Keys::generate())
                .unwrap();
            let publication = fava.to([relay]).publish(event.clone()).unwrap();
            let mut connection = fixture.connects.recv().await.unwrap().succeed();
            let write = connection.writes.recv().await.unwrap();
            assert!(
                matches!(&write.frame, OutboundFrame::Event { event: written } if written.id == event.id)
            );
            write.complete();
            if outcome == DeliveryState::Stopped {
                connection
                    .incoming
                    .send(Err(fava_relays::TransportError::new(
                        "connection lost after submission",
                    )))
                    .await
                    .unwrap();
            } else {
                connection
                    .incoming
                    .send(Ok(InboundFrame::Ok {
                        event_id: event.id,
                        accepted: outcome == DeliveryState::Accepted,
                        message: Some("ordinary response".into()),
                    }))
                    .await
                    .unwrap();
            }
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                loop {
                    if publication
                        .current()
                        .unwrap()
                        .deliveries()
                        .next()
                        .unwrap()
                        .state()
                        == outcome
                    {
                        break;
                    }
                    assert!(publication.changed().await);
                }
            })
            .await
            .expect("publications records the actual relay result");
            tokio::time::timeout(std::time::Duration::from_secs(1), &mut connection.closed)
                .await
                .expect("completed send released socket")
                .unwrap();
            assert_eq!(publication.condition(), PublicationsCondition::Running);
            assert!(
                fixture.connects.try_recv().is_err(),
                "finished or unconfirmed sends do not replay"
            );
            fava.shutdown().await;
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
