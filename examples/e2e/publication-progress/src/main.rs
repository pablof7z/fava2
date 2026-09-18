use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, FavaHandle, Match, Request, Scope, ScopeError, Sent, Sources};
use fava_accounts::Accounts;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_live::{Changes, Live};
use fava_publications::{
    MemoryPublicationStore, Publication, PublicationState, PublicationStore, PublicationStoreState,
    Publications, PublishError, PublishOptions, StoreCommit, StoreFailure,
};
use fava_publications_redb::RedbPublicationStore;
use fava_routing::{Destination, Route, RouteRequest, Router, RouterWork, Routers};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
};
use tokio::io::{AsyncBufReadExt, BufReader};

const OPERATION_DEADLINE: Duration = Duration::from_secs(10);
const SILENCE_OBSERVATION_DEADLINE: Duration = Duration::from_millis(750);
/// The failure endpoint ends a connection right after it reads an EVENT, and
/// otherwise only after two seconds without one. Two connections ended
/// within this deadline therefore each carried the event.
const REWRITE_WITNESS_DEADLINE: Duration = Duration::from_millis(1_500);

fn fixed(relays: impl IntoIterator<Item = RelayUrl>) -> PublishOptions {
    PublishOptions {
        on_relays: relays.into_iter().collect(),
        routing: false,
        ..PublishOptions::default()
    }
}
const ROUTE_CONTROL_KIND: Kind = Kind::Custom(30_078);

type MemoryApp = Fava<MemoryPublicationStore>;
type MemoryPublication = Publication<MemoryPublicationStore>;
type InjectedPublication = Publication<RefuseOneCommitStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

fn on(
    app: &MemoryApp,
    relays: impl IntoIterator<Item = RelayUrl>,
) -> Result<FavaHandle<MemoryPublicationStore>, ScopeError> {
    app.scoped(Scope {
        sources: Sources {
            on_relays: Some(relays.into_iter().collect()),
            ..Sources::default()
        },
        ..Scope::default()
    })
}

fn event_store() -> Result<SqliteEventStore, Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!(
        "fava2-publication-progress-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(SqliteEventStore::create(path, Default::default())?)
}

struct RefuseOneCommitInner {
    durable: Option<RedbPublicationStore>,
    refuse_next: Arc<AtomicBool>,
    closed: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl RefuseOneCommitInner {
    fn durable(&self) -> &RedbPublicationStore {
        self.durable
            .as_ref()
            .expect("durable store is present until final wrapper destruction")
    }
}

impl Drop for RefuseOneCommitInner {
    fn drop(&mut self) {
        drop(
            self.durable
                .take()
                .expect("durable store is present at final wrapper destruction"),
        );
        if let Some(closed) = self
            .closed
            .lock()
            .expect("store close lock poisoned")
            .take()
        {
            let _ = closed.send(());
        }
    }
}

#[derive(Clone)]
struct RefuseOneCommitStore {
    inner: Arc<RefuseOneCommitInner>,
}

impl RefuseOneCommitStore {
    fn new(
        durable: RedbPublicationStore,
    ) -> (Self, Arc<AtomicBool>, tokio::sync::oneshot::Receiver<()>) {
        let refuse_next = Arc::new(AtomicBool::new(false));
        let (closed, closed_receiver) = tokio::sync::oneshot::channel();
        (
            Self {
                inner: Arc::new(RefuseOneCommitInner {
                    durable: Some(durable),
                    refuse_next: Arc::clone(&refuse_next),
                    closed: Mutex::new(Some(closed)),
                }),
            },
            refuse_next,
            closed_receiver,
        )
    }
}

impl PublicationStore for RefuseOneCommitStore {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        self.inner.durable().read()
    }

    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        if self.inner.refuse_next.swap(false, Ordering::AcqRel) {
            StoreCommit::Aborted
        } else {
            self.inner.durable().commit(next)
        }
    }
}

#[derive(Clone)]
struct Options {
    accept: RelayUrl,
    refuse: RelayUrl,
    silence: RelayUrl,
    failure: RelayUrl,
    store_failure: RelayUrl,
    indexer: RelayUrl,
    later: RelayUrl,
    store_path: PathBuf,
    silence_receipt_socket: PathBuf,
}

fn loopback_env(name: &str) -> Result<RelayUrl, Box<dyn Error>> {
    let relay: RelayUrl = std::env::var(name)
        .map_err(|_| io::Error::other(format!("{name} must name an owned fixture")))?
        .parse()?;
    if !relay.as_str().starts_with("ws://127.0.0.1:")
        && !relay.as_str().starts_with("ws://localhost:")
    {
        return Err(io::Error::other(format!("{name} must be a loopback ws:// URL")).into());
    }
    Ok(relay)
}

fn options() -> Result<Options, Box<dyn Error>> {
    Ok(Options {
        accept: loopback_env("FAVA_E2E_ACCEPT_URL")?,
        refuse: loopback_env("FAVA_E2E_REFUSE_URL")?,
        silence: loopback_env("FAVA_E2E_SILENCE_URL")?,
        failure: loopback_env("FAVA_E2E_FAILURE_URL")?,
        store_failure: loopback_env("FAVA_E2E_STORE_FAILURE_URL")?,
        indexer: loopback_env("FAVA_E2E_INDEXER_URL")?,
        later: loopback_env("FAVA_E2E_LATER_URL")?,
        store_path: std::env::var_os("FAVA_E2E_PUBLICATION_STORE_PATH")
            .map(PathBuf::from)
            .ok_or_else(|| {
                io::Error::other(
                    "FAVA_E2E_PUBLICATION_STORE_PATH must name a fresh isolated Redb file",
                )
            })?,
        silence_receipt_socket: std::env::var_os("FAVA_E2E_SILENCE_RECEIPT_SOCKET")
            .map(PathBuf::from)
            .ok_or_else(|| {
                io::Error::other(
                    "FAVA_E2E_SILENCE_RECEIPT_SOCKET must name the owned receipt socket",
                )
            })?,
    })
}

fn memory_app() -> Result<MemoryApp, Box<dyn Error>> {
    let accounts = Accounts::new();
    let events = Events::new(event_store()?);
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    Ok(Fava::new(accounts, events, publications))
}

fn signed(keys: &Keys, content: &str) -> Result<Event, Box<dyn Error>> {
    Ok(EventBuilder::new(Kind::TextNote, content).finalize(keys)?)
}

/// Each destination's outcome by relay, including unanswered destinations.
fn answer_states(state: &PublicationState) -> BTreeMap<RelayUrl, &'static str> {
    state
        .destinations()
        .map(|relay| {
            let outcome = match state.answer(relay) {
                None => UNANSWERED,
                Some(Sent::Accepted { .. }) => ACCEPTED,
                Some(Sent::Refused { .. }) => REFUSED,
            };
            (relay.clone(), outcome)
        })
        .collect()
}

const UNANSWERED: &str = "Unanswered";
const ACCEPTED: &str = "Accepted";
const REFUSED: &str = "Refused";

/// What the refuse fixture answers every EVENT with.
const REFUSAL: &str = "refused by owned fixture";

async fn wait_for_memory_state(
    publication: &MemoryPublication,
    mut matches: impl FnMut(&PublicationState) -> bool,
    description: &str,
) -> Result<PublicationState, Box<dyn Error>> {
    tokio::time::timeout(OPERATION_DEADLINE, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if matches(&state) {
                return Ok::<_, Box<dyn Error>>(state);
            }
            if !publication.changed().await {
                return Err(io::Error::other("Publications observation closed").into());
            }
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded ten seconds")))?
}

async fn observe_silence_receipt(
    socket: &PathBuf,
    event_id: EventId,
) -> Result<(), Box<dyn Error>> {
    let stream = tokio::time::timeout(OPERATION_DEADLINE, tokio::net::UnixStream::connect(socket))
        .await
        .map_err(|_| io::Error::other("silence receipt connection exceeded ten seconds"))??;
    let mut line = String::new();
    tokio::time::timeout(
        OPERATION_DEADLINE,
        BufReader::new(stream).read_line(&mut line),
    )
    .await
    .map_err(|_| io::Error::other("silence EVENT receipt exceeded ten seconds"))??;
    if line.trim_end() != event_id.to_hex() {
        return Err(io::Error::other(format!(
            "silence receipt named {:?}, expected {event_id}",
            line.trim_end()
        ))
        .into());
    }
    Ok(())
}

async fn fixed_scenarios(options: &Options) -> Result<(), Box<dyn Error>> {
    let app = memory_app()?;
    let keys = Keys::generate();

    let exact = signed(&keys, "fixed accept and refusal")?;
    let exact_id = exact.id;
    let fixed = on(&app, [options.accept.clone(), options.refuse.clone()])?.publish(exact)?;
    assert!(fixed.route().is_none());
    let fixed_state =
        wait_for_memory_state(&fixed, |state| state.is_terminal(), "fixed exact outcomes").await?;
    assert_eq!(
        answer_states(&fixed_state),
        BTreeMap::from([
            (options.accept.clone(), ACCEPTED),
            (options.refuse.clone(), REFUSED),
        ])
    );
    assert_eq!(fixed_state.event().map(|event| event.id), Some(exact_id));
    assert!(
        fixed_state.answers().any(|(_, answer)| answer
            == &Sent::Refused {
                message: REFUSAL.into()
            }),
        "the refusal keeps the relay's message"
    );
    assert!(fixed_state.is_terminal());
    assert!(!fixed_state.all_destinations_accepted());
    println!(
        "fixed exact event={} accept=Accepted refuse=Refused terminal=true all_accepted=false",
        exact_id
    );

    let dropped_event = signed(&keys, "fixed transport ending")?;
    let dropped_event_id = dropped_event.id;
    let dropped = on(&app, [options.failure.clone()])?.publish(dropped_event)?;
    // The pool shares one relay per `(URL, required account)` pair; this
    // unscoped lookup retrieves the relay the send uses.
    let failure_relay = app.relays().relay(options.failure.clone());
    let connected = failure_relay.connected();
    // Each connection sets `connected` true, then false when it ends:
    // revision 4 means two connections ended.
    let mut connection_changes = connected.changes();
    tokio::time::timeout(REWRITE_WITNESS_DEADLINE, async {
        while connected.revision() < 4 {
            connection_changes
                .changed()
                .await
                .map_err(|_| io::Error::other("failure relay observation closed"))?;
        }
        Ok::<_, io::Error>(())
    })
    .await
    .map_err(|_| {
        io::Error::other("the failure endpoint did not receive the event on a second connection")
    })??;
    let rewritten = dropped
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared"))?;
    assert_eq!(
        answer_states(&rewritten),
        BTreeMap::from([(options.failure.clone(), UNANSWERED)])
    );
    assert_eq!(
        rewritten.event().map(|event| event.id),
        Some(dropped_event_id)
    );
    assert!(!rewritten.is_terminal());
    assert!(!rewritten.all_destinations_accepted());
    println!(
        "fixed failure event={} connections_ended={} rewritten=true answer=Unanswered terminal=false all_accepted=false",
        dropped_event_id,
        connected.revision() / 2
    );
    drop(failure_relay);

    let silent_event = signed(&keys, "fixed relay silence")?;
    let silent_event_id = silent_event.id;
    let silent = on(&app, [options.silence.clone()])?.publish(silent_event)?;
    let waiting = wait_for_memory_state(
        &silent,
        |state| {
            !state.pending_projection()
                && answer_states(state).get(&options.silence) == Some(&UNANSWERED)
        },
        "silent unanswered destination",
    )
    .await?;
    assert!(!waiting.is_terminal());
    assert!(!waiting.all_destinations_accepted());
    observe_silence_receipt(&options.silence_receipt_socket, silent_event_id).await?;
    let witnessed = silent
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared after silence receipt"))?;
    assert_eq!(
        answer_states(&witnessed).get(&options.silence),
        Some(&UNANSWERED)
    );
    assert_eq!(
        witnessed.event().map(|event| event.id),
        Some(silent_event_id)
    );
    let before = answer_states(&witnessed);
    let deadline = tokio::time::timeout(SILENCE_OBSERVATION_DEADLINE, silent.changed()).await;
    assert!(
        deadline.is_err(),
        "silent fixture produced a publication wake"
    );
    let after = silent
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared"))?;
    assert_eq!(answer_states(&after), before);
    assert_eq!(
        answer_states(&after).get(&options.silence),
        Some(&UNANSWERED)
    );
    assert!(!after.is_terminal());
    println!(
        "fixed silence event={} receipt=witnessed answer=Unanswered observation_deadline_ms=750 terminal=false",
        silent_event_id
    );

    let before = app.publications().current().publications().count();
    let refusal = on(&app, Vec::<RelayUrl>::new())?
        .publish(signed(&keys, "refused fixed publish without relays")?);
    if !matches!(refusal, Err(PublishError::NoDeliveryPath { .. })) {
        return Err(io::Error::other("empty fixed publication was not refused").into());
    }
    assert_eq!(app.publications().current().publications().count(), before);
    println!("fixed empty destinations=refused-before-admission");
    Ok(())
}

/// Routes publications to two fixed relays plus every relay named by the
/// controller's control events on the indexer. Reads get no relays.
struct ExpandingRouter {
    /// The relays the controller's control events name, from one
    /// subscription that asks only the indexer.
    named: Option<Live<BTreeSet<RelayUrl>>>,
    initial: [RelayUrl; 2],
}

impl ExpandingRouter {
    fn new(
        app: &MemoryApp,
        indexer: RelayUrl,
        controller: PublicKey,
        initial: [RelayUrl; 2],
    ) -> Result<Self, Box<dyn Error>> {
        let named = app
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([indexer])),
                    ..Sources::default()
                },
                ..Scope::default()
            })?
            .subscribe(Request::new([Filter::new()
                .kind(ROUTE_CONTROL_KIND)
                .author(controller)]))?
            .flat_map(|control: &Match| control.content().parse::<RelayUrl>().ok());
        Ok(Self {
            named: Some(named),
            initial,
        })
    }
}

impl Router for ExpandingRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let Some(publication) = request.as_publication() else {
            return Box::new(ExpandingWork {
                author: None,
                initial: Vec::new(),
                named: None,
            });
        };
        // The named relays reach `routes` from memory, and their changes
        // wake the engine.
        Box::new(ExpandingWork {
            author: Some(publication.author()),
            initial: self.initial.to_vec(),
            named: self.named.clone(),
        })
    }
}

struct ExpandingWork {
    author: Option<PublicKey>,
    initial: Vec<RelayUrl>,
    named: Option<Live<BTreeSet<RelayUrl>>>,
}

impl RouterWork for ExpandingWork {
    fn routes(&self, _: &[Destination]) -> Vec<Destination> {
        let Some(author) = self.author else {
            return Vec::new();
        };
        let mut relays = self.initial.iter().cloned().collect::<BTreeSet<_>>();
        if let Some(named) = &self.named {
            relays.extend(named.snapshot().iter().cloned());
        }
        relays
            .into_iter()
            .map(|relay| Destination {
                relay,
                filters: Vec::new(),
                covers: BTreeSet::from([author]),
            })
            .collect()
    }

    fn changes(&self) -> Option<Changes> {
        self.named.as_ref().map(Live::changes)
    }
}

async fn wait_for_route(
    route: &Route,
    mut matches: impl FnMut(&fava_routing::RouteState) -> bool,
    description: &str,
) -> Result<std::sync::Arc<fava_routing::RouteState>, Box<dyn Error>> {
    let mut live = route.live();
    tokio::time::timeout(OPERATION_DEADLINE, async {
        loop {
            let snapshot = route.snapshot();
            if matches(&snapshot) {
                return Ok::<_, Box<dyn Error>>(snapshot);
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("Route observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded ten seconds")))?
}

async fn routed_scenario(options: &Options) -> Result<(), Box<dyn Error>> {
    let controller = Keys::generate();
    let accounts = Accounts::new();
    let events = Events::new(event_store()?);
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    let indexer = options.indexer.clone();
    let controller_key = controller.public_key();
    let initial = [options.accept.clone(), options.refuse.clone()];
    let app = Fava::new(accounts, events, publications);
    let router = ExpandingRouter::new(&app, indexer, controller_key, initial)?;
    let app = app.routers(move |_| Routers::new().with(router));

    let event = signed(&Keys::generate(), "routed exact event")?;
    let event_id = event.id;
    let publication = app.publish(event)?;
    let route = publication
        .route()
        .ok_or_else(|| io::Error::other("implicit publication did not retain its Route"))?;
    let mut retained_route_live = route.live();
    let initial_relays = BTreeSet::from([options.accept.clone(), options.refuse.clone()]);
    let initial_route = wait_for_route(
        &route,
        |state| {
            state
                .destinations()
                .iter()
                .map(|destination| destination.relay().clone())
                .collect::<BTreeSet<_>>()
                == initial_relays
        },
        "initial routed selection",
    )
    .await?;
    let route_id = initial_route.id();
    let initial_revision = initial_route.revision();

    let routed_exact = wait_for_memory_state(
        &publication,
        |state| {
            let outcomes = answer_states(state);
            outcomes.get(&options.accept) == Some(&ACCEPTED)
                && outcomes.get(&options.refuse) == Some(&REFUSED)
        },
        "routed exact outcomes",
    )
    .await?;
    assert_eq!(routed_exact.event().map(|event| event.id), Some(event_id));
    assert!(!routed_exact.is_terminal());
    assert!(!routed_exact.all_destinations_accepted());
    println!(
        "routed exact event={} route={} accept=Accepted refuse=Refused terminal=false",
        event_id,
        route_id.get()
    );

    let control =
        EventBuilder::new(ROUTE_CONTROL_KIND, options.later.to_string()).finalize(&controller)?;
    let control_publication = on(&app, [options.indexer.clone()])?.publish(control)?;
    let control_state = wait_for_memory_state(
        &control_publication,
        |state| state.all_destinations_accepted(),
        "route expansion control publication",
    )
    .await?;
    assert!(control_state.is_terminal());

    let expanded_relays = BTreeSet::from([
        options.accept.clone(),
        options.refuse.clone(),
        options.later.clone(),
    ]);
    let expanded = tokio::time::timeout(OPERATION_DEADLINE, async {
        loop {
            let state = route.snapshot();
            if state.id() == route_id
                && state.revision() > initial_revision
                && state
                    .destinations()
                    .iter()
                    .map(|destination| destination.relay().clone())
                    .collect::<BTreeSet<_>>()
                    == expanded_relays
            {
                return Ok::<_, Box<dyn Error>>(state);
            }
            retained_route_live
                .changed()
                .await
                .map_err(|_| io::Error::other("retained Route observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("live Route expansion exceeded ten seconds"))??;
    let acquired = wait_for_memory_state(
        &publication,
        |state| {
            state.event().map(|event| event.id) == Some(event_id)
                && matches!(state.answer(&options.later), Some(Sent::Accepted { .. }))
        },
        "later routed delivery",
    )
    .await?;
    assert_eq!(
        answer_states(&acquired),
        BTreeMap::from([
            (options.accept.clone(), ACCEPTED),
            (options.refuse.clone(), REFUSED),
            (options.later.clone(), ACCEPTED),
        ])
    );
    assert_eq!(acquired.event().map(|event| event.id), Some(event_id));
    assert!(!acquired.is_terminal());
    assert!(!acquired.all_destinations_accepted());
    println!(
        "routed acquired route={} revision={} later={} event={} answer=Accepted terminal=false",
        expanded.id().get(),
        expanded.revision().get(),
        options.later,
        event_id
    );
    Ok(())
}

async fn wait_for_injected_state(
    publication: &InjectedPublication,
    mut matches: impl FnMut(&PublicationState) -> bool,
    description: &str,
) -> Result<PublicationState, Box<dyn Error>> {
    tokio::time::timeout(OPERATION_DEADLINE, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if matches(&state) {
                return Ok::<_, Box<dyn Error>>(state);
            }
            if !publication.changed().await {
                return Err(io::Error::other("Publications observation closed").into());
            }
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded ten seconds")))?
}

async fn store_failure_scenario(options: &Options) -> Result<(), Box<dyn Error>> {
    let durable = RedbPublicationStore::create(&options.store_path)?;
    let (store, refuse_next, store_closed) = RefuseOneCommitStore::new(durable);
    let accounts = Accounts::new();
    let events = Events::new(event_store()?);
    // Admitted before the app has relays: no relay can answer, and so no
    // delivery can be recorded, until the refusal below is armed.
    let publications = Publications::new(store, accounts.clone(), events.clone())?;
    let event = signed(&Keys::generate(), "durable owner failure")?;
    let event_id = event.id;
    let publication = publications.publish(
        event,
        fixed([options.store_failure.clone(), options.refuse.clone()]),
    )?;
    let publication_id = publication.id();
    let waiting = wait_for_injected_state(
        &publication,
        |state| {
            !state.pending_projection()
                && answer_states(state)
                    == BTreeMap::from([
                        (options.store_failure.clone(), UNANSWERED),
                        (options.refuse.clone(), UNANSWERED),
                    ])
                && state.event().map(|event| event.id) == Some(event_id)
        },
        "durable unanswered destinations",
    )
    .await?;
    assert!(!waiting.is_terminal());

    assert!(!refuse_next.swap(true, Ordering::AcqRel));
    println!("store injection=refuse-one-post-admission-commit armed=true");
    println!(
        "publication-progress store-failure-ready publication={} event={}",
        publication_id, event_id
    );
    io::stdout().flush()?;

    // Assembling the app gives Publications its relays and starts both
    // sends. The store-failure relay never answers; the refuse relay's
    // answer is the next commit, which the store refuses.
    let app = Fava::new(accounts, events, publications.clone());
    // The store takes the refusal flag back when it refuses a commit. From
    // then on, every call that needs a write returns the store's failure.
    let failure = tokio::time::timeout(OPERATION_DEADLINE, async {
        while refuse_next.load(Ordering::Acquire) {
            if !publication.changed().await {
                return Err::<_, Box<dyn Error>>(
                    io::Error::other("Publications observation closed").into(),
                );
            }
        }
        match publications.publish(
            signed(&Keys::generate(), "after the refused commit")?,
            fixed([options.store_failure.clone()]),
        ) {
            Err(PublishError::Failed { error, .. }) => Ok(error),
            Err(error) => Err(error.into()),
            Ok(_) => {
                Err(io::Error::other("the owner took a write after the refused commit").into())
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("store-owner failure exceeded ten seconds"))??;
    let failed_state = publication
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared after owner failure"))?;
    // The refused commit recorded the refuse relay's answer; neither
    // delivery moved.
    let unanswered = BTreeMap::from([
        (options.store_failure.clone(), UNANSWERED),
        (options.refuse.clone(), UNANSWERED),
    ]);
    assert_eq!(answer_states(&failed_state), unanswered);
    assert!(!failed_state.is_terminal());
    assert!(!failed_state.all_destinations_accepted());
    println!(
        "store injection=PublicationStore-Aborted answer=refuse-relay-Refused owner=Failed destinations=Unanswered terminal=false all_accepted=false diagnostic={}",
        failure
    );

    app.shutdown().await;
    drop(app);
    drop(publication);
    drop(publications);
    tokio::time::timeout(OPERATION_DEADLINE, store_closed)
        .await
        .map_err(|_| io::Error::other("failed owner retained its storage beyond ten seconds"))?
        .map_err(|_| io::Error::other("storage close observation was dropped"))?;

    let reopened = RedbPublicationStore::open(&options.store_path)?;
    let rebuilt_accounts = Accounts::new();
    let rebuilt_events = Events::new(event_store()?);
    let rebuilt = Publications::new(reopened, rebuilt_accounts, rebuilt_events)?;
    let rebuilt_snapshot = rebuilt.current();
    let rebuilt_state = rebuilt_snapshot
        .publication(publication_id)
        .ok_or_else(|| io::Error::other("reconstructed owner lost durable publication"))?;
    assert_eq!(rebuilt_state.event().map(|event| event.id), Some(event_id));
    assert_eq!(answer_states(rebuilt_state), unanswered);
    assert!(!rebuilt_state.is_terminal());
    assert!(
        rebuilt
            .publish(
                signed(&Keys::generate(), "reconstructed owner takes writes")?,
                fixed([options.store_failure.clone()])
            )
            .is_ok(),
        "the reconstructed owner takes writes"
    );
    println!(
        "store owner=reconstructed publication={} event={} prior_failed_transition_not_terminal=true",
        publication_id, event_id
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let options = options()?;
    fixed_scenarios(&options).await?;
    routed_scenario(&options).await?;
    store_failure_scenario(&options).await?;
    println!("publication-progress scenarios=passed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn close_notification_follows_final_redb_destruction() {
        let path = std::env::temp_dir().join(format!(
            "fava-publication-progress-drop-order-{}-{}.redb",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock predates Unix epoch")
                .as_nanos()
        ));
        let durable = RedbPublicationStore::create(&path).expect("create isolated Redb store");
        let (store, _refuse_next, closed) = RefuseOneCommitStore::new(durable);
        let reopen_path = path.clone();
        let waiter = tokio::spawn(async move {
            closed.await.expect("store close notification dropped");
            RedbPublicationStore::open(reopen_path)
                .expect("close notification preceded final Redb destruction")
        });

        tokio::task::spawn_blocking(move || drop(store))
            .await
            .expect("store destruction task panicked");
        let reopened = tokio::time::timeout(OPERATION_DEADLINE, waiter)
            .await
            .expect("store close notification exceeded ten seconds")
            .expect("store reopen task panicked");
        drop(reopened);
        std::fs::remove_file(path).expect("remove isolated Redb store");
    }
}
