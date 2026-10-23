//! Current shared REPL commands and read foundations.

use std::collections::BTreeSet;
use std::sync::Arc;

use clap::Subcommand;
use fava::{Fava, FilterInput, Scope, Sources, Subscription, Update};
use fava_event_model::Event;
use fava_live::{Capture, Live};
use fava_relay::ReqState;
use fava_signer_local::LocalSigner;
use futures_util::stream::{FuturesUnordered, StreamExt};
use nostr::prelude::{Filter, Keys, Kind, PublicKey, RelayUrl, ToBech32};

use crate::{CommandError, Output, Session, collect_events};

/// `/key`, shared by each REPL that needs disposable test identities.
#[derive(Subcommand)]
pub enum KeyCommand {
    /// Generates a key pair: `{ secret_key, public_key, public_key_hex }`.
    Generate,
}

impl KeyCommand {
    pub async fn run(self, _: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Generate => {
                let keys = Keys::generate();
                Ok(Output::record([
                    (
                        "secret_key",
                        keys.secret_key()
                            .to_bech32()
                            .expect("a generated secret key encodes as nsec")
                            .into(),
                    ),
                    ("public_key", keys.public_key().into()),
                    ("public_key_hex", keys.public_key().to_hex().into()),
                ]))
            }
        }
    }
}

/// `/account`, backed by the fava-accounts owner assembled by fava.
#[derive(Subcommand)]
pub enum AccountCommand {
    /// Attaches this local secret key as a signer: `{ public_key }`.
    #[command(name = "add-signer")]
    AddSigner { secret_key: String },
    /// Selects a known account for scoped signing: `{ public_key }`.
    Select { public_key: PublicKey },
}

impl AccountCommand {
    pub async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::AddSigner { secret_key } => {
                let keys =
                    Keys::parse(&secret_key).map_err(|error| CommandError::from_error(&error))?;
                let public_key = session
                    .fava()
                    .accounts()
                    .add_signer(Arc::new(LocalSigner::new(keys)));
                Ok(Output::record([("public_key", public_key.into())]))
            }
            Self::Select { public_key } => {
                session
                    .fava()
                    .accounts()
                    .select_account(public_key)
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("public_key", public_key.into())]))
            }
        }
    }
}

/// `/scope`, the shared additive default operation scope.
#[derive(Subcommand)]
pub enum ScopeCommand {
    /// Adds relays later operations ask unless they name their own.
    Apply {
        #[arg(long = "relay", required = true)]
        relays: Vec<RelayUrl>,
    },
}

impl ScopeCommand {
    pub async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let Self::Apply { relays } = self;
        let relays: BTreeSet<_> = relays.into_iter().collect();
        session.fava().apply(default_relay_scope(relays.clone()));
        Ok(Output::record([(
            "relays",
            Output::List(relays.iter().map(Into::into).collect()),
        )]))
    }
}

fn default_relay_scope(relays: BTreeSet<RelayUrl>) -> Scope {
    Scope {
        sources: Sources {
            on_relays: Some(relays),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Opens one current public scoped read on exactly one relay.
pub fn subscribe_on(
    fava: &Fava,
    relay: RelayUrl,
    filter_input: impl Into<FilterInput>,
) -> (Subscription, Live<Arc<[Arc<Event>]>>) {
    collect_events(
        &fava.scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                ..Default::default()
            },
            ..Default::default()
        }),
        filter_input,
    )
}

/// Waits for every current relay demand to reach EOSE, failing on CLOSED.
pub async fn wait_for_eose(subscription: &Subscription) -> Result<(), CommandError> {
    wait_for_eose_after_first_read(subscription, std::future::ready(())).await
}

async fn wait_for_eose_after_first_read(
    subscription: &Subscription,
    after_first_read: impl std::future::Future<Output = ()>,
) -> Result<(), CommandError> {
    let mut demands = subscription.requests();
    let mut after_first_read = Some(after_first_read);
    loop {
        let current = demands.capture();
        let mut complete = !current.value().is_empty();
        let mut progress_changes = FuturesUnordered::new();
        for demand in current.value().iter() {
            let mut progress = demand.progress.clone();
            let frozen = progress.capture();
            if let Some(after_first_read) = after_first_read.take() {
                after_first_read.await;
            }
            match &frozen.value().state {
                ReqState::Closed(message) => {
                    return Err(CommandError::new(format!(
                        "{} closed the query: {message}",
                        demand.relay
                    )));
                }
                _ if frozen.value().eose => {}
                _ => complete = false,
            }
            progress_changes.push(async move { progress.changed().await });
        }
        if complete {
            return Ok(());
        }
        tokio::select! {
            changed = demands.changed() => changed.map_err(|_| CommandError::new("the demand observation closed"))?,
            _ = progress_changes.next(), if !progress_changes.is_empty() => {}
        }
    }
}

/// Waits for every current relay demand to reach EOSE and for the event
/// observation to satisfy `done`. EOSE says the relay caught up; it does not
/// prove that a later accepted event has reached the observation.
/// `done` receives independently sampled event and demand levels.
pub async fn wait_for_events(
    subscription: &Subscription,
    records: &mut Live<Arc<[Arc<Event>]>>,
    mut done: impl FnMut(&[Arc<Event>], &[fava::RelayRequest]) -> bool,
) -> Result<Capture<Arc<[Arc<Event>]>>, CommandError> {
    let mut demands = subscription.requests();
    loop {
        let level = records.capture();
        let current_demands = demands.snapshot();
        let mut complete = !current_demands.is_empty();
        let mut progress_changes = FuturesUnordered::new();
        for demand in current_demands.iter() {
            let mut progress = demand.progress.clone();
            let current = progress.capture();
            match &current.value().state {
                ReqState::Closed(message) => {
                    return Err(CommandError::new(format!(
                        "{} closed the query: {message}",
                        demand.relay
                    )));
                }
                _ if current.value().eose => {}
                _ => complete = false,
            }
            progress_changes.push(async move { progress.changed().await });
        }
        if complete && done(level.value().as_ref(), current_demands.as_ref()) {
            return Ok(level);
        }
        tokio::select! {
            changed = records.changed() => changed.map_err(|_| CommandError::new("the event collection closed"))?,
            changed = demands.changed() => changed.map_err(|_| CommandError::new("the demand observation closed"))?,
            _ = progress_changes.next(), if !progress_changes.is_empty() => {}
        }
    }
}

/// Builds the current live filter input for an author set. Replacing `authors`
/// refilters the existing subscription instead of opening another read path.
pub fn live_author_filters(kind: Kind, authors: Live<BTreeSet<PublicKey>>) -> FilterInput {
    FilterInput::live(
        authors.map(move |authors| vec![Filter::new().kind(kind).authors(authors.iter().copied())]),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use e2e_support::MemoryPublicationStore;
    use fava_live::Value;
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_routing::{Destination, Router, RouterObservation, RouterWork, Routers};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys};
    use tokio::sync::{mpsc, oneshot};

    use super::*;

    #[derive(Clone)]
    struct TestTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(Some(serde_json::json!({ "name": "test relay" }))) })
        }
    }

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    #[derive(Clone)]
    struct ChangingRouter(Value<RouterObservation>);

    impl Router for ChangingRouter {
        fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn RouterWork> {
            Box::new(ChangingWork(self.0.live()))
        }
    }

    struct ChangingWork(Live<RouterObservation>);

    impl RouterWork for ChangingWork {
        fn routes(&self, _: &[Destination]) -> RouterObservation {
            self.0.snapshot().as_ref().clone()
        }

        fn changes(&self) -> Option<fava_live::Changes> {
            Some(self.0.changes())
        }
    }

    #[tokio::test]
    async fn live_authors_refilter_one_relay_subscription_after_eose() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            crate::run::memory_cache(),
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let direct = Keys::generate();
        let replacement = Keys::generate();
        let authors = fava_live::Value::new(BTreeSet::from([direct.public_key()]));
        let (subscription, mut records) = subscribe_on(
            &fava,
            relay,
            live_author_filters(Kind::TextNote, authors.live()),
        );
        let mut changes = records.changes();

        let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(written)),
                    incoming: received,
                })
                .is_ok(),
            "relay dropped the test connection"
        );
        let subscription_id = match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected a query request, got {frame:?}"),
        };

        let event = EventBuilder::new(Kind::TextNote, "direct")
            .finalize(&direct)
            .unwrap();
        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: event.clone(),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changes.changed())
            .await
            .unwrap()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), wait_for_eose(&subscription))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(records.snapshot().as_ref()[0].id, event.id);

        let mut waited = Box::pin(wait_for_events(
            &subscription,
            &mut records,
            |records, _| records.is_empty(),
        ));
        tokio::select! {
            _ = &mut waited => panic!("old request completed before the author replacement"),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        authors
            .set(BTreeSet::from([replacement.public_key()]))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), changes.changed())
            .await
            .unwrap()
            .unwrap();
        let replacement_id = loop {
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Req {
                    subscription_id, ..
                } => break subscription_id,
                OutboundFrame::Close { .. } => {}
                frame => panic!("expected replacement query request, got {frame:?}"),
            }
        };
        tokio::select! {
            _ = &mut waited => panic!("replaced request completed from the old EOSE"),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: replacement_id,
            }))
            .await
            .unwrap();
        let level = tokio::time::timeout(Duration::from_secs(1), &mut waited)
            .await
            .unwrap()
            .unwrap();
        assert!(level.value().is_empty());
    }

    #[tokio::test]
    async fn waits_for_matching_event_after_eose() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            crate::run::memory_cache(),
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let keys = Keys::generate();
        let (subscription, mut records) = subscribe_on(
            &fava,
            relay.clone(),
            Filter::new().kind(Kind::TextNote).author(keys.public_key()),
        );

        let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(written)),
                    incoming: received,
                })
                .is_ok(),
            "relay dropped the test connection"
        );
        let subscription_id = match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected a query request, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
        wait_for_eose(&subscription).await.unwrap();

        let event = EventBuilder::new(Kind::TextNote, "after eose")
            .finalize(&keys)
            .unwrap();
        let mut waited = Box::pin(wait_for_events(
            &subscription,
            &mut records,
            |records, _| records.iter().any(|record| record.id == event.id),
        ));
        tokio::select! {
            _ = &mut waited => panic!("EOSE completed record observation early"),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: event.clone(),
            }))
            .await
            .unwrap();
        let level = tokio::time::timeout(Duration::from_secs(1), &mut waited)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(level.value().as_ref()[0].id, event.id);
    }

    #[tokio::test]
    async fn seed_limit_does_not_cap_older_live_events_after_eose() {
        use fava_event_model::{EventChange, EventWithRelays};
        use nostr::prelude::Timestamp;

        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let keys = Keys::generate();
        let stored = EventBuilder::new(Kind::TextNote, "newest stored")
            .custom_created_at(Timestamp::from_secs(20))
            .finalize(&keys)
            .unwrap();
        let omitted = EventBuilder::new(Kind::TextNote, "outside the seed limit")
            .custom_created_at(Timestamp::from_secs(10))
            .finalize(&keys)
            .unwrap();
        let cache = crate::run::memory_cache();
        for event in [stored.clone(), omitted] {
            // A relay showed both events, which admits them to the relay-scoped subscription.
            cache.write(&EventChange {
                event: Some(EventWithRelays {
                    event: Arc::new(event.into()),
                    relays: [relay.clone()].into(),
                }),
                ..Default::default()
            });
        }
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            cache,
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let (subscription, mut events) = subscribe_on(
            &fava,
            relay.clone(),
            Filter::new()
                .kind(Kind::TextNote)
                .author(keys.public_key())
                .limit(1),
        );
        assert_eq!(
            events
                .snapshot()
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
            vec![stored.id]
        );

        let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(written)),
                    incoming: received,
                })
                .is_ok()
        );
        let subscription_id = match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id,
                filters,
                ..
            } => {
                assert_eq!(filters[0].limit, Some(1));
                subscription_id
            }
            frame => panic!("expected a query request, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: subscription_id.clone(),
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), wait_for_eose(&subscription))
            .await
            .unwrap()
            .unwrap();
        let demand = subscription.requests().snapshot()[0].progress.clone();
        assert!(demand.snapshot().eose);
        assert_eq!(demand.snapshot().state, ReqState::Active);

        let event = EventBuilder::new(Kind::TextNote, "older live event after EOSE")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: event.clone(),
            }))
            .await
            .unwrap();
        let level = tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_events(&subscription, &mut events, |events, _| {
                events.iter().any(|held| held.id == event.id)
            }),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            level
                .value()
                .iter()
                .map(|event| event.id)
                .collect::<Vec<_>>(),
            vec![stored.id, event.id]
        );
        let requests = subscription.requests().snapshot();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].relay, relay);
        assert!(requests[0].progress.ptr_eq(&demand));
        assert_eq!(demand.snapshot().state, ReqState::Active);
        assert!(demand.snapshot().eose);
        assert!(!demand.is_closed());
    }

    #[tokio::test]
    async fn wait_for_eose_arms_progress_before_the_frozen_read_handoff() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            crate::run::memory_cache(),
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let (subscription, _) = subscribe_on(&fava, relay, Filter::new().kind(Kind::TextNote));

        let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(written)),
                    incoming: received,
                })
                .is_ok(),
            "relay dropped the test connection"
        );
        let subscription_id = match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected a query request, got {frame:?}"),
        };
        let mut observed = subscription.requests().snapshot()[0].progress.clone();

        tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_eose_after_first_read(&subscription, async move {
                incoming
                    .send(Ok(InboundFrame::Eose { subscription_id }))
                    .await
                    .unwrap();
                loop {
                    let current = observed.capture();
                    if current.value().eose {
                        break;
                    }
                    observed.changed().await.unwrap();
                }
            }),
        )
        .await
        .expect("EOSE after the frozen read wakes the armed cursor")
        .unwrap();
    }

    #[tokio::test]
    async fn waits_for_an_added_route_eose_without_a_record() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            crate::run::memory_cache(),
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let second = RelayUrl::parse("wss://second.example").unwrap();
        let router = ChangingRouter(Value::new(RouterObservation {
            destinations: vec![Destination {
                relay: first.clone(),
                filters: vec![Filter::new().kind(Kind::TextNote)],
                covers: BTreeSet::new(),
            }],
            finished: false,
        }));
        fava.routing().install(Routers::new().with(router.clone()));
        let (subscription, mut records) =
            collect_events(&fava.default(), Filter::new().kind(Kind::TextNote));
        let route_added = Arc::new(AtomicBool::new(false));
        let waiting_for_route = Arc::clone(&route_added);
        let mut waited = Box::pin(wait_for_events(&subscription, &mut records, move |_, _| {
            waiting_for_route.load(Ordering::SeqCst)
        }));

        let first_session =
            tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
                .await
                .unwrap()
                .unwrap();
        let (first_written, mut first_outbound) = mpsc::unbounded_channel();
        let (first_incoming, first_received) = mpsc::channel(1);
        assert!(
            first_session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(first_written)),
                    incoming: first_received,
                })
                .is_ok()
        );
        let first_request = match first_outbound.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected first route request, got {frame:?}"),
        };
        first_incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: first_request,
            }))
            .await
            .unwrap();
        tokio::select! {
            _ = &mut waited => panic!("first route completed before a route was added"),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }

        router
            .0
            .set(RouterObservation {
                destinations: vec![
                    Destination {
                        relay: first,
                        filters: vec![Filter::new().kind(Kind::TextNote)],
                        covers: BTreeSet::new(),
                    },
                    Destination {
                        relay: second,
                        filters: vec![Filter::new().kind(Kind::TextNote)],
                        covers: BTreeSet::new(),
                    },
                ],
                finished: false,
            })
            .unwrap();
        route_added.store(true, Ordering::SeqCst);

        let second_session =
            tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
                .await
                .unwrap()
                .unwrap();
        let (second_written, mut second_outbound) = mpsc::unbounded_channel();
        let (second_incoming, second_received) = mpsc::channel(1);
        assert!(
            second_session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(second_written)),
                    incoming: second_received,
                })
                .is_ok()
        );
        let second_request = match second_outbound.recv().await.unwrap() {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected added route request, got {frame:?}"),
        };
        tokio::select! {
            _ = &mut waited => panic!("added route completed before its EOSE"),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        second_incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: second_request,
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), &mut waited)
            .await
            .unwrap()
            .unwrap();
    }

    #[test]
    fn default_scope_adds_its_relays_without_making_them_exclusive() {
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let second = RelayUrl::parse("wss://second.example").unwrap();
        let scope = default_relay_scope(BTreeSet::from([first.clone(), second.clone()]));

        assert_eq!(
            scope.sources.on_relays,
            Some(BTreeSet::from([first, second]))
        );
        assert_eq!(scope.sources.exclusive_relays, Update::Inherit);
    }
}
