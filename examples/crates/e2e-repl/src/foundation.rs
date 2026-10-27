//! Current shared REPL commands and read foundations.

use std::collections::BTreeSet;
use std::sync::Arc;

use clap::Subcommand;
use fava::{Fava, FilterInput, Scope, Sources, Subscription, Update};
use fava_accounts::Signer;
use fava_live::{Capture, Live};
use fava_nip19::{Nip19, encode};
use fava_primitives::{Event, Filter, Kind, PublicKey, RelayUrl};
use fava_relay::ReqState;
use fava_signer_local::LocalSigner;
use futures_util::stream::{FuturesUnordered, StreamExt};

use crate::{
    Binding, CommandError, ObjectRef, Output, Session, collect_events, parse_private_key,
    parse_public_key,
};

/// `/key`, shared by each REPL that needs disposable test identities.
#[derive(Subcommand)]
pub enum KeyCommand {
    /// Generates a key pair: `{ private_key, public_key, nsec, npub }`.
    Generate,
}

impl KeyCommand {
    pub async fn run(self, _: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::Generate => {
                let signer = LocalSigner::generate();
                let public_key = signer.public_key();
                let private_key = signer.private_key_bytes();
                Ok(Binding::from(Output::record([
                    (
                        "private_key",
                        private_key
                            .iter()
                            .map(|byte| format!("{byte:02x}"))
                            .collect::<String>()
                            .into(),
                    ),
                    ("public_key", public_key.into()),
                    (
                        "nsec",
                        encode(&Nip19::Nsec(private_key))
                            .expect("a 32-byte private key always encodes")
                            .into(),
                    ),
                    (
                        "npub",
                        encode(&Nip19::Npub(public_key))
                            .expect("a 32-byte public key always encodes")
                            .into(),
                    ),
                ])))
            }
        }
    }
}

/// `/account`, backed by the fava-accounts owner assembled by fava.
#[derive(Subcommand)]
pub enum AccountCommand {
    /// Generates a private key, attaches it as a local signer and returns the account, which
    /// reads as `{ npub, pubkey }`. It selects nothing.
    New,
    /// Attaches a local private key (hex, nsec or a password-protected ncryptsec1, which asks
    /// for its `Password:`) as a signer and returns the account, which reads as
    /// `{ npub, pubkey }`.
    #[command(name = "add-signer")]
    AddSigner { private_key: String },
    /// Selects a known account as the current account: `{ public_key }`. Signing does not use it.
    Select {
        #[arg(value_parser = parse_public_key)]
        public_key: PublicKey,
    },
}

impl AccountCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::New => Ok(attach(session, LocalSigner::generate())),
            Self::AddSigner { private_key } => {
                let encrypted = private_key
                    .get(..10)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("ncryptsec1"));
                let private_key = if encrypted {
                    let password = session.password().await?;
                    tokio::task::spawn_blocking(move || {
                        fava_nip49::decrypt(&private_key, &password)
                    })
                    .await
                    .map_err(|error| CommandError::from_error(&error))?
                    .map_err(|error| CommandError::new(error.to_string()))?
                } else {
                    parse_private_key(&private_key)?
                };
                let signer = LocalSigner::from_private_key_bytes(private_key)
                    .ok_or_else(|| CommandError::new("not a valid secp256k1 private key"))?;
                Ok(attach(session, signer))
            }
            Self::Select { public_key } => {
                session
                    .fava()
                    .accounts()
                    .select_account(public_key)
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([("public_key", public_key.into())]).into())
            }
        }
    }
}

fn attach(session: &Session, signer: LocalSigner) -> Binding {
    let public_key = session.fava().accounts().add_signer(Arc::new(signer));
    ObjectRef::Account(public_key).into()
}

/// An account as it reads: `{ npub, pubkey }`.
pub(crate) fn account_output(public_key: PublicKey) -> Output {
    Output::record([
        (
            "npub",
            encode(&Nip19::Npub(public_key))
                .expect("a 32-byte public key always encodes")
                .into(),
        ),
        ("pubkey", public_key.into()),
    ])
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
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let Self::Apply { relays } = self;
        let relays: BTreeSet<_> = relays.into_iter().collect();
        session.fava().apply(default_relay_scope(relays.clone()));
        Ok(Output::record([(
            "relays",
            Output::List(relays.iter().map(Into::into).collect()),
        )])
        .into())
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
    use fava_test_support::TestAccount;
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
        let direct = TestAccount::new("direct");
        let replacement = TestAccount::new("replacement");
        let authors = fava_live::Value::new(BTreeSet::from([direct.public_key()]));
        let (subscription, mut records) = subscribe_on(
            &fava,
            relay,
            live_author_filters(Kind::TEXT_NOTE, authors.live()),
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

        let event = direct.note("direct", 1).await;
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
        let keys = TestAccount::new("author");
        let (subscription, mut records) = subscribe_on(
            &fava,
            relay.clone(),
            Filter::new()
                .kind(Kind::TEXT_NOTE)
                .author(keys.public_key()),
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

        let event = keys.note("after eose", 1).await;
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
    async fn wait_for_eose_arms_progress_before_the_frozen_read_handoff() {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            crate::run::memory_cache(),
            Arc::new(TestTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let (subscription, _) = subscribe_on(&fava, relay, Filter::new().kind(Kind::TEXT_NOTE));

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
                filters: vec![Filter::new().kind(Kind::TEXT_NOTE)],
                covers: BTreeSet::new(),
            }],
            finished: false,
        }));
        fava.routing().install(Routers::new().with(router.clone()));
        let (subscription, mut records) =
            collect_events(&fava.default(), Filter::new().kind(Kind::TEXT_NOTE));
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
                        filters: vec![Filter::new().kind(Kind::TEXT_NOTE)],
                        covers: BTreeSet::new(),
                    },
                    Destination {
                        relay: second,
                        filters: vec![Filter::new().kind(Kind::TEXT_NOTE)],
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
