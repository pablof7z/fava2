//! Thin production assembly for autonomous Fava domain owners.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;

use fava_accounts::{AccountError, Accounts, AccountsSnapshot, SignError, Signer};
use fava_event_store::EventStore;
use fava_events::{Delivery, Events};
use fava_publications::{
    Publication, PublicationId, PublicationInput, PublicationStore, Publications, PublishError,
    WriteRelays,
};
use fava_relay::{AuthenticationPolicy, AuthenticationSigner, BoxFuture, RelayContext, Transport};
use fava_routing::{Routers, Routing};
use fava_subscriptions::Subscriptions;
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, RelayUrl, Tag};

pub use fava_events::{AcceptError, EventRecord, Source, Watch};
pub use fava_relay::{Count, Relay, RelayDocument, Req, ReqItem, Sent};
pub use fava_relay_pools::RelayPool;
pub use fava_subscriptions::{
    Item, LiveFilter, Match, RelayReply, RelayStatus, Request, Results, SubscribeError,
    Subscription,
};

/// Assembly and delegation only; each domain owner retains its own truth.
#[derive(Clone)]
pub struct Fava<P: PublicationStore, S: EventStore> {
    accounts: Accounts,
    events: Events<S>,
    subscriptions: Subscriptions,
    publications: Publications<P, S>,
    relays: RelayPool,
    routing: Routing,
}

struct AccountAuthenticationSigner(Accounts);

impl AuthenticationSigner for AccountAuthenticationSigner {
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>> {
        let accounts = self.0.clone();
        Box::pin(async move {
            let builder = EventBuilder::new(Kind::from(22242), "")
                .tag(Tag::parse(["relay", relay.as_str()]).map_err(|error| error.to_string())?)
                .tag(
                    Tag::parse(["challenge", challenge.as_str()])
                        .map_err(|error| error.to_string())?,
                );
            let signing = accounts.wait_and_sign(builder, account);
            let mut changes = signing.live();
            loop {
                match signing.snapshot().as_ref() {
                    Some(Ok(event)) => return Ok(event.clone()),
                    Some(Err(error)) => return Err(error.to_string()),
                    None => changes.changed().await.map_err(|_| {
                        "Accounts closed before authentication signing completed".to_string()
                    })?,
                }
            }
        })
    }
}

impl<P: PublicationStore, S: EventStore> Fava<P, S> {
    /// Production assembly with the WebSocket/NIP-11 adapter and declining
    /// authentication policy. No application relay driver is required.
    pub fn new(accounts: Accounts, events: Events<S>, publications: Publications<P, S>) -> Self {
        let relays = RelayPool::new(RelayContext::new(
            Arc::new(WebSocketTransport::new()),
            Arc::new(events.clone()),
        ));
        Self::assemble(accounts, events, publications, relays)
    }

    /// Assembly seam used by platform transports and deterministic fixtures.
    pub fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events<S>,
        publications: Publications<P, S>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self {
        let relays = RelayPool::new(RelayContext::with_authentication(
            transport,
            Arc::new(events.clone()),
            policy,
            Arc::new(AccountAuthenticationSigner(accounts.clone())),
        ));
        Self::assemble(accounts, events, publications, relays)
    }

    fn assemble(
        accounts: Accounts,
        events: Events<S>,
        publications: Publications<P, S>,
        relays: RelayPool,
    ) -> Self {
        let routing = Routing::new();
        let subscriptions = Subscriptions::new(events.clone())
            .with_relays(Some(routing.clone()), relays.clone())
            .with_unsigned(publications.unsigned());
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

    /// The app's relays: holding a relay from it keeps that relay connected.
    pub fn relays(&self) -> &RelayPool {
        &self.relays
    }

    /// Lists the app's routers, in the order they run, while this `Fava` is
    /// being built. `build` receives this otherwise complete `Fava`, so routers
    /// use it like any app code. Call it once.
    pub fn routers(self, build: impl FnOnce(&Self) -> Routers) -> Self {
        let routers = build(&self);
        self.routing
            .install(routers)
            .expect("a Fava being built installs its routers once");
        self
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
    ) -> Result<Publication<P, S>, PublishError> {
        let publication = publication.into();
        validate_app_publication(&publication)?;
        self.publications.publish(publication)
    }
    pub fn to(&self, relays: impl IntoIterator<Item = RelayUrl>) -> WriteAt<'_, P, S> {
        WriteAt {
            fava: self,
            relays: WriteRelays::to(relays),
            account: None,
        }
    }
    pub fn with_account(&self, account: PublicKey) -> ActingAs<'_, P, S> {
        ActingAs {
            fava: self,
            account,
        }
    }
    pub fn publications(&self) -> Publications<P, S> {
        self.publications.clone()
    }
    pub fn publication(&self, id: PublicationId) -> Option<Publication<P, S>> {
        self.publications
            .current()
            .publication(id)
            .map(|_| self.publications.publication(id))
    }
    /// Accepts an event as originating from this application.
    pub fn accept(&self, event: Event) -> Result<(), AcceptError<S::Error>> {
        self.events
            .accept(&[Delivery {
                event: Arc::new(event),
                source: Source::Local,
            }])
            .into_iter()
            .next()
            .expect("one delivery has one result")
    }
    /// Opens a local event-cache watch over `filters`.
    pub fn watch(&self, filters: Vec<Filter>) -> Result<Watch, S::Error> {
        self.events.watch(filters).map(|(watch, _)| watch)
    }
    /// Returns cached events matching any filter and optional source set.
    pub fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, S::Error> {
        self.events.query(filters, sources)
    }
    /// Counts cached events matching any filter and optional source set.
    pub fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, S::Error> {
        self.events.count(filters, sources)
    }
    /// Subscribes to events: the matching events the cache holds and the
    /// app's unsigned publications, then everything that starts or stops
    /// matching. The request is routed, and relays are asked for it.
    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        self.subscriptions.subscribe(request)
    }
    /// Stops admission synchronously. Await the owned future for all assembly
    /// and domain tasks, including started blocking jobs, to release resources.
    /// A Fava that is never shut down keeps its store and connections alive.
    /// Drop independently retained owner/store/Publication handles before
    /// reopening storage; immutable snapshots may remain readable throughout.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<P, S> {
        let subscriptions = self.subscriptions.shutdown();
        let publications = self.publications.shutdown();
        let relays = self.relays.shutdown();
        let routing = self.routing.shutdown();
        let accounts = self.accounts.shutdown();
        self.events.shutdown();
        async move {
            tokio::join!(subscriptions, publications, relays, routing, accounts);
        }
    }
}

pub struct ActingAs<'a, P: PublicationStore, S: EventStore> {
    fava: &'a Fava<P, S>,
    account: PublicKey,
}
impl<P: PublicationStore, S: EventStore> ActingAs<'_, P, S> {
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.fava.accounts.sign(event, Some(self.account))
    }
    pub fn publish(
        &self,
        publication: impl Into<PublicationInput>,
    ) -> Result<Publication<P, S>, PublishError> {
        let publication = publication.into();
        validate_app_publication(&publication)?;
        self.fava
            .publications
            .publish_as(publication, Some(self.account))
    }
    pub fn to(&self, relays: impl IntoIterator<Item = RelayUrl>) -> WriteAt<'_, P, S> {
        WriteAt {
            fava: self.fava,
            relays: WriteRelays::to(relays),
            account: Some(self.account),
        }
    }
}

pub struct WriteAt<'a, P: PublicationStore, S: EventStore> {
    fava: &'a Fava<P, S>,
    relays: WriteRelays,
    account: Option<PublicKey>,
}
impl<P: PublicationStore, S: EventStore> WriteAt<'_, P, S> {
    pub fn publish(
        &self,
        publication: impl Into<PublicationInput>,
    ) -> Result<Publication<P, S>, PublishError> {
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
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_live::Live;
    use fava_publications::{
        DeliveryState, MemoryPublicationStore, PublicationInput, PublicationStore,
        PublicationStoreState, StoreCommit, StoreFailure, WriteRelays,
    };
    use fava_relay::{
        Decline, InboundFrame, OutboundFrame,
        channel_transport::{ChannelConnection, ChannelTransport, Control},
    };
    use fava_routing::{Destination, RouteRequest, Router, RouterWork};
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Signature};
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    const BOUND: Duration = Duration::from_secs(1);
    static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

    type App<P = MemoryPublicationStore> = Fava<P, SqliteEventStore>;

    fn event_owner() -> Events<SqliteEventStore> {
        let path = std::env::temp_dir().join(format!(
            "fava-unit-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        Events::new(SqliteEventStore::create(path, Default::default()).unwrap())
    }

    fn app_with<P: PublicationStore>(store: P) -> (App<P>, Control) {
        let accounts = Accounts::new();
        let events = event_owner();
        let publications = Publications::new(store, accounts.clone(), events.clone()).unwrap();
        let (transport, control) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        (fava, control)
    }

    fn app() -> (App, Control) {
        app_with(MemoryPublicationStore::new())
    }

    fn relay() -> RelayUrl {
        "wss://relay.example".parse().unwrap()
    }

    async fn connect(control: &mut Control) -> ChannelConnection {
        tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .expect("no connection was opened")
            .unwrap()
            .succeed()
    }

    async fn written(connection: &mut ChannelConnection) -> OutboundFrame {
        let write = tokio::time::timeout(BOUND, connection.writes.recv())
            .await
            .expect("nothing was written")
            .unwrap();
        let frame = write.frame.clone();
        write.complete();
        frame
    }

    #[test]
    fn event_facade_accepts_queries_counts_and_watches() {
        let (fava, _control) = app();
        let note = EventBuilder::new(Kind::TextNote, "facade")
            .finalize(&Keys::generate())
            .unwrap();

        fava.accept(note.clone()).unwrap();

        let filter = Filter::new().id(note.id);
        let records = fava.query(std::slice::from_ref(&filter), None).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].sources(), &BTreeSet::from([Source::Local]));
        assert_eq!(
            fava.count(std::slice::from_ref(&filter), None).unwrap(),
            records.len() as u64
        );

        let watch = fava.watch(vec![filter]).unwrap();
        assert!(watch.current().contains_key(&note.id));
    }

    #[tokio::test]
    async fn event_facade_reports_invalid_signature_and_shutdown() {
        let (fava, _control) = app();
        let valid = EventBuilder::new(Kind::TextNote, "invalid facade event")
            .finalize(&Keys::generate())
            .unwrap();
        let invalid = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags.clone(),
            valid.content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        assert!(matches!(
            fava.accept(invalid),
            Err(AcceptError::BadSignature)
        ));

        let shutdown = fava.shutdown();
        assert!(matches!(fava.accept(valid), Err(AcceptError::Closed)));
        shutdown.await;
    }

    /// Whether the publication owner stopped after a store failure: a call
    /// that needs a write returns the error.
    fn owner_failed<P: PublicationStore>(publications: &Publications<P, SqliteEventStore>) -> bool {
        let probe = EventBuilder::new(Kind::TextNote, "probe")
            .finalize(&Keys::generate())
            .unwrap();
        matches!(
            publications.publish(PublicationInput::signed(probe, WriteRelays::to([]))),
            Err(PublishError::Failed { .. })
        )
    }

    async fn delivery_is(
        publication: &Publication<impl PublicationStore, SqliteEventStore>,
        state: DeliveryState,
    ) {
        tokio::time::timeout(BOUND, async {
            loop {
                if publication
                    .current()
                    .unwrap()
                    .deliveries()
                    .any(|delivery| delivery.state() == &state)
                {
                    break;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("the delivery never reached the expected state");
    }

    #[tokio::test]
    async fn one_relay_handle_gives_req_send_and_nip11() {
        let (fava, mut control) = app();
        let relay = fava.relays().relay(relay());
        let _req = relay.req([Filter::new()]);
        let _send = tokio::spawn(
            relay.send(
                EventBuilder::new(Kind::TextNote, "handoff")
                    .finalize(&Keys::generate())
                    .unwrap(),
            ),
        );
        let _document = relay.nip11();
        let mut connection = connect(&mut control).await;
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { .. }
        ));
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Req { .. }
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
                .await
                .is_err(),
            "the REQ and the send share one connection"
        );
        assert_eq!(
            tokio::time::timeout(BOUND, control.documents.recv())
                .await
                .unwrap()
                .unwrap()
                .relay,
            relay.url().clone()
        );
    }

    #[tokio::test]
    async fn ordinary_explicit_publish_and_subscribe_need_no_relay_driver() {
        let (fava, mut control) = app();
        let subscription = fava
            .subscribe(
                Request::new([Filter::new().kind(Kind::TextNote)])
                    .only_from(Live::fixed(BTreeSet::from([relay()]))),
            )
            .unwrap();
        let mut connection = connect(&mut control).await;
        let OutboundFrame::Req {
            subscription_id, ..
        } = written(&mut connection).await
        else {
            panic!("expected REQ");
        };
        connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        let results = subscription.live();
        tokio::time::timeout(BOUND, async {
            while !results
                .snapshot()
                .relays
                .get(&relay())
                .is_some_and(|reply| reply.eose)
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the relay's EOSE was not reported");

        let event = EventBuilder::new(Kind::TextNote, "ordinary explicit publish")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava.to([relay()]).publish(event.clone()).unwrap();
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { event: written } if written.id == event.id
        ));
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            }))
            .await
            .unwrap();
        delivery_is(
            &publication,
            DeliveryState::Accepted {
                message: String::new(),
            },
        )
        .await;
        assert!(results.snapshot().events.contains_key(&event.id));
    }

    struct CountingRouter {
        calls: Arc<AtomicUsize>,
        relay: RelayUrl,
    }

    impl Router for CountingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::new(Fixed(Destination {
                relay: self.relay.clone(),
                filters: Vec::new(),
                covers: BTreeSet::new(),
            }))
        }
    }

    struct Fixed(Destination);

    impl RouterWork for Fixed {
        fn routes(&self, _: &[Destination]) -> Vec<Destination> {
            vec![self.0.clone()]
        }
    }

    #[tokio::test]
    async fn explicit_publication_bypasses_routing_and_empty_selection_stays_invalid() {
        let calls = Arc::new(AtomicUsize::new(0));
        let (fava, _control) = app();
        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: "wss://implicit.example".parse().unwrap(),
            })
        });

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
    async fn publication_failure_withdraws_its_send_without_stopping_an_unrelated_req() {
        let store = MemoryPublicationStore::new();
        let (fava, mut control) = app_with(store.clone());
        let relay = fava.relays().relay(relay());
        let mut req = relay.req([Filter::new().kind(Kind::Metadata)]);
        let mut connection = connect(&mut control).await;
        let OutboundFrame::Req {
            subscription_id, ..
        } = written(&mut connection).await
        else {
            panic!("expected REQ");
        };

        let event = EventBuilder::new(Kind::TextNote, "withdraw while waiting")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava
            .to([relay.url().clone()])
            .publish(event.clone())
            .unwrap();
        let id = publication.id();
        drop(publication); // UI lifetime does not withdraw the durable demand.
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { event: written } if written.id == event.id
        ));

        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "durable admission became indeterminate",
        )));
        let another = EventBuilder::new(Kind::TextNote, "failed durable admission")
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            fava.to([relay.url().clone()]).publish(another),
            Err(PublishError::Indeterminate { .. })
        ));
        let publications = fava.publications();
        assert!(owner_failed(&publications));

        connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        assert_eq!(
            tokio::time::timeout(BOUND, req.next()).await.unwrap(),
            Some(ReqItem::Eose),
            "publication withdrawal stopped an unrelated REQ"
        );
        let state = publications.current();
        let delivery = state.publication(id).unwrap().deliveries().next().unwrap();
        assert_eq!(delivery.event_id(), event.id);
        assert_eq!(delivery.state(), &DeliveryState::Waiting);
        assert!(control.connects.try_recv().is_err());
    }

    #[tokio::test]
    async fn the_relays_answer_finishes_a_delivery_and_releases_its_connection() {
        for accepted in [true, false] {
            let (fava, mut control) = app();
            let event = EventBuilder::new(Kind::TextNote, "ordinary relay result")
                .finalize(&Keys::generate())
                .unwrap();
            let publication = fava.to([relay()]).publish(event.clone()).unwrap();
            let mut connection = connect(&mut control).await;
            assert!(matches!(
                written(&mut connection).await,
                OutboundFrame::Event { event: written } if written.id == event.id
            ));
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: event.id,
                    accepted,
                    message: Some("ordinary response".into()),
                }))
                .await
                .unwrap();
            let message = "ordinary response".to_string();
            let expected = if accepted {
                DeliveryState::Accepted { message }
            } else {
                DeliveryState::Refused { message }
            };
            delivery_is(&publication, expected).await;
            tokio::time::timeout(BOUND, &mut connection.closed)
                .await
                .expect("a finished send kept its connection")
                .unwrap();
            assert!(
                control.connects.try_recv().is_err(),
                "finished sends do not repeat"
            );
            fava.shutdown().await;
        }
    }

    #[tokio::test]
    async fn ack_survives_failed_delivery_record_without_resend_or_false_nonacceptance() {
        let store = FailThirdCommit {
            durable: MemoryPublicationStore::new(),
            attempted: MemoryPublicationStore::new(),
            commits: Arc::new(AtomicUsize::new(0)),
        };
        let attempted = store.attempted.clone();
        let commits = Arc::clone(&store.commits);
        let (fava, mut control) = app_with(store);
        let event = EventBuilder::new(Kind::TextNote, "record failure")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava.to([relay()]).publish(event.clone()).unwrap();
        let id = publication.id();
        drop(publication); // transient observation is unrelated to durable intent
        let mut connection = connect(&mut control).await;
        written(&mut connection).await;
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
        tokio::time::timeout(BOUND, async {
            while commits.load(Ordering::SeqCst) < 3 {
                changes.changed().await.unwrap();
            }
        })
        .await
        .expect("the delivery was never recorded");
        assert!(
            owner_failed(&publications),
            "delivery recording failure was not surfaced"
        );
        tokio::time::timeout(BOUND, &mut connection.closed)
            .await
            .expect("the answered send kept its connection")
            .unwrap();
        // Inspect the actual rejected commit through the public store/owner
        // boundary, independently of the durable state that remained Waiting.
        let attempted = Publications::new(attempted, fava.accounts(), event_owner())
            .unwrap()
            .current();
        let attempted_delivery = attempted
            .publication(id)
            .unwrap()
            .deliveries()
            .next()
            .unwrap();
        assert_eq!(attempted_delivery.event_id(), event.id);
        assert_eq!(
            attempted_delivery.state(),
            &DeliveryState::Accepted {
                message: String::new()
            }
        );
        let delivery = publications
            .current()
            .publication(id)
            .unwrap()
            .deliveries()
            .next()
            .unwrap()
            .clone();
        assert_eq!(delivery.state(), &DeliveryState::Waiting);
        assert_eq!(delivery.event_id(), event.id);
        assert!(
            control.connects.try_recv().is_err(),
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
            &DeliveryState::Waiting,
            "shutdown leaves the failed owner's unrecorded delivery Waiting"
        );
    }
}
