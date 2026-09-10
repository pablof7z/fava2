use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::future::Future;
use std::io::{self, Write};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_live::{Live, Value};
use fava_publications::{
    DeliveryState, MemoryPublicationStore, Publication, PublicationState, PublicationStore,
    PublicationStoreState, Publications, PublicationsCondition, PublishError, StoreCommit,
    StoreFailure,
};
use fava_publications_redb::RedbPublicationStore;
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, SourceKind};
use fava_routing::{InitialCheck, Route, RoutePortion, Router, RouterOutput, Routers};
use fava_subscriptions::{Subscriptions, SupportingState, SupportingSubscription};
use nostr::prelude::{Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::task::TaskTracker;

const OPERATION_DEADLINE: Duration = Duration::from_secs(10);
const SILENCE_OBSERVATION_DEADLINE: Duration = Duration::from_millis(750);
const ROUTE_CONTROL_KIND: Kind = Kind::Custom(30_078);

type MemoryApp = Fava<MemoryPublicationStore, MemoryEventStore>;
type MemoryPublication = Publication<MemoryPublicationStore, MemoryEventStore>;
type InjectedPublication = Publication<RefuseOneCommitStore, MemoryEventStore>;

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
    let events = Events::new(MemoryEventStore::new())?;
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

fn delivery_states(state: &PublicationState) -> BTreeMap<RelayUrl, DeliveryState> {
    state
        .deliveries()
        .map(|delivery| (delivery.relay().clone(), delivery.state()))
        .collect()
}

fn ensure_running(publication: &MemoryPublication) -> Result<(), Box<dyn Error>> {
    match publication.condition() {
        PublicationsCondition::Running => Ok(()),
        PublicationsCondition::Failed(error) => {
            Err(io::Error::other(format!("Publications owner failed: {error}")).into())
        }
        PublicationsCondition::Closed => Err(io::Error::other("Publications owner closed").into()),
    }
}

async fn wait_for_memory_state(
    publication: &MemoryPublication,
    mut matches: impl FnMut(&PublicationState) -> bool,
    description: &str,
) -> Result<PublicationState, Box<dyn Error>> {
    tokio::time::timeout(OPERATION_DEADLINE, async {
        loop {
            ensure_running(publication)?;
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
    let fixed = app
        .to([options.accept.clone(), options.refuse.clone()])
        .publish(exact)?;
    assert!(fixed.route().is_none());
    let fixed_state =
        wait_for_memory_state(&fixed, |state| state.is_terminal(), "fixed exact outcomes").await?;
    assert_eq!(
        delivery_states(&fixed_state),
        BTreeMap::from([
            (options.accept.clone(), DeliveryState::Accepted),
            (options.refuse.clone(), DeliveryState::Refused),
        ])
    );
    assert!(
        fixed_state
            .deliveries()
            .all(|delivery| delivery.event_id() == exact_id)
    );
    assert!(fixed_state.is_terminal());
    assert!(!fixed_state.all_destinations_accepted());
    println!(
        "fixed exact event={} accept=Accepted refuse=Refused terminal=true all_accepted=false",
        exact_id
    );

    let stopped_event = signed(&keys, "fixed transport ending")?;
    let stopped_event_id = stopped_event.id;
    let stopped = app.to([options.failure.clone()]).publish(stopped_event)?;
    let stopped_state = wait_for_memory_state(
        &stopped,
        |state| {
            state
                .deliveries()
                .any(|delivery| delivery.state() == DeliveryState::Stopped)
        },
        "fixed stopped outcome",
    )
    .await?;
    assert!(
        stopped_state
            .deliveries()
            .all(|delivery| delivery.event_id() == stopped_event_id)
    );
    assert!(stopped_state.is_terminal());
    assert!(!stopped_state.all_destinations_accepted());
    println!(
        "fixed failure event={} delivery=Stopped terminal=true all_accepted=false",
        stopped_event_id
    );

    let silent_event = signed(&keys, "fixed relay silence")?;
    let silent_event_id = silent_event.id;
    let silent = app.to([options.silence.clone()]).publish(silent_event)?;
    let waiting = wait_for_memory_state(
        &silent,
        |state| {
            state
                .deliveries()
                .any(|delivery| delivery.state() == DeliveryState::Waiting)
        },
        "silent delivery admission",
    )
    .await?;
    assert!(!waiting.is_terminal());
    assert!(!waiting.all_destinations_accepted());
    observe_silence_receipt(&options.silence_receipt_socket, silent_event_id).await?;
    let witnessed = silent
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared after silence receipt"))?;
    assert_eq!(
        delivery_states(&witnessed).get(&options.silence),
        Some(&DeliveryState::Waiting)
    );
    assert!(
        witnessed
            .deliveries()
            .all(|delivery| delivery.event_id() == silent_event_id)
    );
    let before = delivery_states(&witnessed);
    let deadline = tokio::time::timeout(SILENCE_OBSERVATION_DEADLINE, silent.changed()).await;
    assert!(
        deadline.is_err(),
        "silent fixture produced a publication wake"
    );
    let after = silent
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared"))?;
    assert_eq!(delivery_states(&after), before);
    assert_eq!(
        delivery_states(&after).get(&options.silence),
        Some(&DeliveryState::Waiting)
    );
    assert!(!after.is_terminal());
    println!(
        "fixed silence event={} receipt=witnessed delivery=Waiting observation_deadline_ms=750 terminal=false",
        silent_event_id
    );

    let empty = app
        .to(Vec::<RelayUrl>::new())
        .publish(signed(&keys, "invalid empty destination set")?);
    assert!(matches!(empty, Err(PublishError::EmptyDestinations)));
    println!("fixed empty destinations=refused-before-admission");
    Ok(())
}

struct ExpandingRouter {
    subscriptions: Subscriptions<MemoryEventStore>,
    indexer: RelayUrl,
    controller: PublicKey,
    initial: [RelayUrl; 2],
    runtime: ExpandingRouterRuntime,
}

impl ExpandingRouter {
    fn new(
        subscriptions: &Subscriptions<MemoryEventStore>,
        indexer: RelayUrl,
        controller: PublicKey,
        initial: [RelayUrl; 2],
    ) -> Self {
        Self {
            subscriptions: subscriptions.execution_clone(),
            indexer,
            controller,
            initial,
            runtime: ExpandingRouterRuntime::new(),
        }
    }
}

impl Router for ExpandingRouter {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput> {
        if portion.as_publication().is_none() {
            return RouterOutput::fixed([]);
        }
        let support = self.subscriptions.support(Query::only_from(
            [Filter::new()
                .kind(ROUTE_CONTROL_KIND)
                .author(self.controller)],
            [self.indexer.clone()],
        ));
        let Ok(support) = support else {
            return Value::new(RouterOutput::new([], InitialCheck::Failed)).live();
        };
        self.runtime.request(support, self.initial.clone())
    }

    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.runtime.shutdown()
    }
}

struct ExpandingRouterRuntime {
    gate: Mutex<Option<Vec<Weak<ExpandingLookup>>>>,
    tasks: TaskTracker,
}

impl ExpandingRouterRuntime {
    fn new() -> Self {
        Self {
            gate: Mutex::new(Some(Vec::new())),
            tasks: TaskTracker::new(),
        }
    }

    fn request(
        &self,
        support: SupportingSubscription<Event>,
        initial: [RelayUrl; 2],
    ) -> Live<RouterOutput> {
        let mut changes = support.changes();
        let lookup = Arc::new(ExpandingLookup {
            support: Mutex::new(Some(Arc::new(support))),
            value: Value::new(RouterOutput::new(
                initial.iter().cloned(),
                InitialCheck::Checking,
            )),
            initial,
            task: Mutex::new(None),
        });
        let weak = Arc::downgrade(&lookup);
        let future = async move {
            loop {
                let changed = changes.changed().await;
                let Some(lookup) = weak.upgrade() else {
                    return;
                };
                lookup.refresh();
                if changed.is_err() {
                    return;
                }
            }
        };
        let tracked = {
            let mut gate = self.gate.lock().expect("expanding router gate poisoned");
            let Some(lookups) = gate.as_mut() else {
                lookup.close();
                return lookup.value.live().retain_registration(lookup.clone());
            };
            lookups.retain(|lookup| lookup.strong_count() != 0);
            lookups.push(Arc::downgrade(&lookup));
            self.tasks.track_future(future)
        };
        lookup.refresh();
        let task = tokio::spawn(tracked).abort_handle();
        *lookup.task.lock().expect("expanding router task poisoned") = Some(task);
        lookup.value.live().retain_registration(lookup)
    }

    fn begin_shutdown(&self) {
        let lookups = self
            .gate
            .lock()
            .expect("expanding router gate poisoned")
            .take()
            .unwrap_or_default();
        self.tasks.close();
        for lookup in lookups.into_iter().filter_map(|lookup| lookup.upgrade()) {
            lookup.close();
        }
    }

    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.begin_shutdown();
        let tasks = self.tasks.clone();
        Box::pin(async move { tasks.wait().await })
    }
}

impl Drop for ExpandingRouterRuntime {
    fn drop(&mut self) {
        self.begin_shutdown();
    }
}

struct ExpandingLookup {
    support: Mutex<Option<Arc<SupportingSubscription<Event>>>>,
    value: Value<RouterOutput>,
    initial: [RelayUrl; 2],
    task: Mutex<Option<tokio::task::AbortHandle>>,
}

impl ExpandingLookup {
    fn refresh(&self) {
        let support = self
            .support
            .lock()
            .expect("expanding lookup poisoned")
            .clone();
        let Some(support) = support else {
            return;
        };
        let next = expanding_output(&self.initial, &support.snapshot());
        if next != *self.value.snapshot() {
            let _ = self.value.set(next);
        }
    }

    fn close(&self) {
        self.support
            .lock()
            .expect("expanding lookup poisoned")
            .take();
        if let Some(task) = self
            .task
            .lock()
            .expect("expanding router task poisoned")
            .take()
        {
            task.abort();
        }
        self.value.close();
    }
}

impl Drop for ExpandingLookup {
    fn drop(&mut self) {
        self.close();
    }
}

fn expanding_output(initial: &[RelayUrl; 2], state: &SupportingState<Event>) -> RouterOutput {
    let mut candidates = initial.iter().cloned().collect::<BTreeSet<_>>();
    for value in state.result().values() {
        if let Ok(relay) = value.value().content.parse::<RelayUrl>() {
            candidates.insert(relay);
        }
    }
    let relay_sources: Vec<_> = state
        .result()
        .sources()
        .iter()
        .filter(|source| matches!(source.kind(), SourceKind::Relay { .. }))
        .collect();
    let check = if state.failed()
        || relay_sources
            .iter()
            .any(|source| source.failure().is_some())
    {
        InitialCheck::Failed
    } else if !relay_sources.is_empty()
        && relay_sources.iter().all(|source| {
            matches!(
                source.initial_response(),
                InitialResponse::Processed {
                    outcome: InitialResponseOutcome::Succeeded,
                    ..
                }
            )
        })
    {
        InitialCheck::Succeeded
    } else {
        InitialCheck::Checking
    };
    RouterOutput::new(candidates, check)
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
    let events = Events::new(MemoryEventStore::new())?;
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    let app = Fava::new(accounts, events, publications);
    app.install_routers(Routers::new().with(ExpandingRouter::new(
        app.subscriptions(),
        options.indexer.clone(),
        controller.public_key(),
        [options.accept.clone(), options.refuse.clone()],
    )))
    .map_err(|error| io::Error::other(format!("routing installation failed: {error:?}")))?;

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
            let outcomes = delivery_states(state);
            outcomes.get(&options.accept) == Some(&DeliveryState::Accepted)
                && outcomes.get(&options.refuse) == Some(&DeliveryState::Refused)
        },
        "routed exact outcomes",
    )
    .await?;
    assert!(
        routed_exact
            .deliveries()
            .all(|delivery| delivery.event_id() == event_id)
    );
    assert!(!routed_exact.is_terminal());
    assert!(!routed_exact.all_destinations_accepted());
    println!(
        "routed exact event={} route={} accept=Accepted refuse=Refused terminal=false",
        event_id,
        route_id.get()
    );

    let control =
        EventBuilder::new(ROUTE_CONTROL_KIND, options.later.to_string()).finalize(&controller)?;
    let control_publication = app.to([options.indexer.clone()]).publish(control)?;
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
            state.deliveries().any(|delivery| {
                delivery.relay() == &options.later
                    && delivery.event_id() == event_id
                    && delivery.state() == DeliveryState::Accepted
            })
        },
        "later routed delivery",
    )
    .await?;
    assert_eq!(
        delivery_states(&acquired),
        BTreeMap::from([
            (options.accept.clone(), DeliveryState::Accepted),
            (options.refuse.clone(), DeliveryState::Refused),
            (options.later.clone(), DeliveryState::Accepted),
        ])
    );
    assert!(
        acquired
            .deliveries()
            .all(|delivery| delivery.event_id() == event_id)
    );
    assert!(!acquired.is_terminal());
    assert!(!acquired.all_destinations_accepted());
    println!(
        "routed acquired route={} revision={} later={} event={} delivery=Accepted terminal=false",
        expanded.id().get(),
        expanded.revision().get(),
        options.later,
        event_id
    );
    Ok(())
}

fn store_app(
    store: RefuseOneCommitStore,
) -> Result<Fava<RefuseOneCommitStore, MemoryEventStore>, Box<dyn Error>> {
    let accounts = Accounts::new();
    let events = Events::new(MemoryEventStore::new())?;
    let publications = Publications::new(store, accounts.clone(), events.clone())?;
    Ok(Fava::new(accounts, events, publications))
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
            if matches!(publication.condition(), PublicationsCondition::Failed(_)) {
                return Err(io::Error::other("Publications failed before fixture arming").into());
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
    let app = store_app(store)?;
    let event = signed(&Keys::generate(), "durable owner failure")?;
    let event_id = event.id;
    let publication = app.to([options.store_failure.clone()]).publish(event)?;
    let publication_id = publication.id();
    let waiting = wait_for_injected_state(
        &publication,
        |state| {
            state.deliveries().any(|delivery| {
                delivery.relay() == &options.store_failure
                    && delivery.event_id() == event_id
                    && delivery.state() == DeliveryState::Waiting
            })
        },
        "durable waiting delivery",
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

    let failure = tokio::time::timeout(OPERATION_DEADLINE, async {
        loop {
            if let PublicationsCondition::Failed(error) = publication.condition() {
                return Ok::<_, Box<dyn Error>>(error);
            }
            if !publication.changed().await {
                return Err(io::Error::other("Publications observation closed").into());
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("store-owner failure exceeded ten seconds"))??;
    let failed_state = publication
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared after owner failure"))?;
    assert_eq!(
        delivery_states(&failed_state).get(&options.store_failure),
        Some(&DeliveryState::Waiting)
    );
    assert!(!failed_state.is_terminal());
    assert!(!failed_state.all_destinations_accepted());
    assert!(!refuse_next.load(Ordering::Acquire));
    println!(
        "store injection=PublicationStore-Aborted owner=Failed terminal=false all_accepted=false diagnostic={}",
        failure
    );

    app.shutdown().await;
    drop(app);
    drop(publication);
    tokio::time::timeout(OPERATION_DEADLINE, store_closed)
        .await
        .map_err(|_| io::Error::other("failed owner retained its storage beyond ten seconds"))?
        .map_err(|_| io::Error::other("storage close observation was dropped"))?;

    let reopened = RedbPublicationStore::open(&options.store_path)?;
    let rebuilt_accounts = Accounts::new();
    let rebuilt_events = Events::new(MemoryEventStore::new())?;
    let rebuilt = Publications::new(reopened, rebuilt_accounts, rebuilt_events)?;
    let rebuilt_snapshot = rebuilt.current();
    let rebuilt_state = rebuilt_snapshot
        .publication(publication_id)
        .ok_or_else(|| io::Error::other("reconstructed owner lost durable publication"))?;
    assert_eq!(rebuilt_state.materialization().event_id(), Some(event_id));
    assert_eq!(
        delivery_states(rebuilt_state).get(&options.store_failure),
        Some(&DeliveryState::Waiting)
    );
    assert!(!rebuilt_state.is_terminal());
    assert!(matches!(
        rebuilt_snapshot.condition(),
        PublicationsCondition::Running
    ));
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
