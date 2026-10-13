use super::*;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tags, ToBech32};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn filter(authors: impl IntoIterator<Item = PublicKey>) -> Filter {
    Filter::new().kind(Kind::Metadata).authors(authors)
}
fn read(authors: impl IntoIterator<Item = PublicKey>) -> RouteRequest {
    RouteRequest::read([filter(authors)], [])
}
fn pick(name: &str, authors: impl IntoIterator<Item = PublicKey> + Clone) -> Destination {
    Destination {
        relay: relay(name),
        filters: vec![filter(authors.clone())],
        covers: authors.into_iter().collect(),
    }
}
fn refresh(route: &Route) {
    route.registration.upgrade().unwrap().refresh();
}
fn relays(route: &Route) -> Vec<RelayUrl> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|destination| destination.relay().clone())
        .collect()
}
fn filters_on(route: &Route, relay: &RelayUrl) -> Vec<Filter> {
    route
        .snapshot()
        .destinations()
        .iter()
        .find(|destination| destination.relay() == relay)
        .map(|destination| destination.filters().to_vec())
        .unwrap_or_default()
}

/// Picks whatever the test sets and records what it saw from earlier routers.
#[derive(Clone)]
struct ControlledWork {
    picks: Value<Vec<Destination>>,
    seen: Arc<Mutex<Vec<Vec<Destination>>>>,
}
impl RouterWork for ControlledWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        self.seen.lock().unwrap().push(earlier.to_vec());
        RouterObservation {
            destinations: self.picks.snapshot().as_ref().clone(),
            finished: true,
        }
    }
    fn changes(&self) -> Option<Changes> {
        Some(self.picks.live().changes())
    }
}
#[derive(Clone, Default)]
struct Controlled(Arc<Mutex<Vec<ControlledWork>>>);
impl Controlled {
    fn work(&self, index: usize) -> ControlledWork {
        self.0.lock().unwrap()[index].clone()
    }
}
impl Router for Controlled {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        let work = ControlledWork {
            picks: Value::new(Vec::new()),
            seen: Arc::default(),
        };
        self.0.lock().unwrap().push(work.clone());
        Box::new(work)
    }
}

/// Covers, on one relay, every read author no earlier destination covers.
struct CoverRest(RelayUrl);
struct CoverRestWork {
    relay: RelayUrl,
    request: RouteRequest,
}
impl RouterWork for CoverRestWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        let covered: BTreeSet<_> = earlier
            .iter()
            .flat_map(|d| d.covers.iter().copied())
            .collect();
        let Some(read) = self.request.as_read() else {
            return RouterObservation {
                destinations: Vec::new(),
                finished: true,
            };
        };
        let destinations = read
            .filters()
            .iter()
            .filter_map(|filter| {
                let rest: BTreeSet<_> = filter
                    .authors
                    .iter()
                    .flatten()
                    .filter(|author| !covered.contains(author))
                    .copied()
                    .collect();
                (!rest.is_empty()).then(|| {
                    let mut narrow = filter.clone();
                    narrow.authors = Some(rest.clone());
                    Destination {
                        relay: self.relay.clone(),
                        filters: vec![narrow],
                        covers: rest,
                    }
                })
            })
            .collect();
        RouterObservation {
            destinations,
            finished: true,
        }
    }
}
impl Router for CoverRest {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(CoverRestWork {
            relay: self.0.clone(),
            request: request.clone(),
        })
    }
}

/// Always includes its relay for the whole request, covering no one.
struct Include(RelayUrl);
struct IncludeWork(Destination);
impl RouterWork for IncludeWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![self.0.clone()],
            finished: true,
        }
    }
}
impl Router for Include {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(IncludeWork(Destination {
            relay: self.0.clone(),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
            covers: BTreeSet::new(),
        }))
    }
}

#[test]
fn routers_without_changes_need_no_runtime_and_owner_drop_closes_views() {
    let engine = Routing::new();
    engine.install(Routers::new().with(Include(relay("app"))));
    let route = engine.route(read([Keys::generate().public_key()]));
    assert_eq!(relays(&route), vec![relay("app")]);
    drop(engine);
    assert!(route.live().is_closed());
    assert_eq!(route.snapshot().destinations().len(), 1);
}

#[tokio::test]
async fn each_router_sees_what_earlier_routers_picked_in_this_pass() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let first = Controlled::default();
    let second = Controlled::default();
    let engine = Routing::new();
    engine.install(Routers::new().with(first.clone()).with(second.clone()));
    let route = engine.route(read([alice, bob]));
    first
        .work(0)
        .picks
        .set(vec![pick("alice", [alice])])
        .unwrap();
    refresh(&route);
    let seen = second.work(0).seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(seen, vec![pick("alice", [alice])]);
    assert!(first.work(0).seen.lock().unwrap().iter().all(Vec::is_empty));
    engine.shutdown().await;
}

#[tokio::test]
async fn the_last_router_covers_only_what_nothing_earlier_covers_and_its_picks_stay() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let outbox = Controlled::default();
    let engine = Routing::new();
    engine.install(
        Routers::new()
            .with(outbox.clone())
            .with(CoverRest(relay("fallback"))),
    );
    let route = engine.route(read([alice, bob]));
    assert_eq!(
        filters_on(&route, &relay("fallback")),
        vec![filter([alice, bob])]
    );

    outbox
        .work(0)
        .picks
        .set(vec![pick("alice", [alice])])
        .unwrap();
    refresh(&route);
    assert_eq!(filters_on(&route, &relay("alice")), vec![filter([alice])]);
    assert!(
        filters_on(&route, &relay("fallback")).contains(&filter([bob])),
        "the fallback relay now covers only bob"
    );

    outbox
        .work(0)
        .picks
        .set(vec![pick("alice", [alice]), pick("bob", [bob])])
        .unwrap();
    refresh(&route);
    assert_eq!(
        relays(&route),
        vec![relay("alice"), relay("bob"), relay("fallback")],
        "a route only grows: fallback stays after real relays arrive"
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn an_included_relay_that_covers_no_one_does_not_stop_the_last_router() {
    let alice = Keys::generate().public_key();
    let engine = Routing::new();
    engine.install(
        Routers::new()
            .with(Include(relay("app")))
            .with(CoverRest(relay("fallback"))),
    );
    let route = engine.route(read([alice]));
    assert_eq!(relays(&route), vec![relay("app"), relay("fallback")]);
    engine.shutdown().await;
}

#[tokio::test]
async fn reads_and_publications_follow_the_same_rules() {
    let alice_keys = Keys::generate();
    let alice = alice_keys.public_key();
    let bob = Keys::generate().public_key();
    let tags = Tags::from_list(vec![
        nostr::prelude::Tag::parse(["p", bob.to_hex().as_str()]).unwrap(),
    ]);
    let event = EventBuilder::new(Kind::TextNote, "hi")
        .tags(tags)
        .finalize(&alice_keys)
        .unwrap();
    let request = RouteRequest::publication(event);
    assert_eq!(
        recipients(request.as_publication().unwrap()),
        BTreeSet::from([bob])
    );
    let router = Controlled::default();
    let engine = Routing::new();
    engine.install(Routers::new().with(router.clone()));
    let route = engine.route(request);
    router
        .work(0)
        .picks
        .set(vec![Destination {
            relay: relay("author"),
            filters: Vec::new(),
            covers: BTreeSet::from([alice]),
        }])
        .unwrap();
    refresh(&route);
    assert_eq!(relays(&route), vec![relay("author")]);
    assert!(route.snapshot().destinations()[0].filters().is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn routes_opened_before_installation_stay_empty_until_routers_arrive() {
    let engine = Routing::new();
    let route = engine.route(read([Keys::generate().public_key()]));
    assert!(route.snapshot().destinations().is_empty());
    engine.install(Routers::new().with(CoverRest(relay("fallback"))));
    assert_eq!(relays(&route), vec![relay("fallback")]);
    engine.shutdown().await;
}

#[test]
fn publication_recipients_keep_tolerant_public_key_parsing() {
    let keys = Keys::generate();
    let recipient = Keys::generate().public_key();
    let hex_recipient = Keys::generate().public_key();
    let ignored = Keys::generate().public_key();
    let event = EventBuilder::new(Kind::TextNote, "recipients")
        .tags([
            nostr::prelude::Tag::parse([
                "p",
                recipient.to_bech32().unwrap().as_str(),
                "relay",
                "extra",
            ])
            .unwrap(),
            nostr::prelude::Tag::parse(["p", hex_recipient.to_hex().as_str()]).unwrap(),
            nostr::prelude::Tag::parse(["p", hex_recipient.to_hex().as_str()]).unwrap(),
            nostr::prelude::Tag::parse(["P", ignored.to_hex().as_str()]).unwrap(),
            nostr::prelude::Tag::parse(["p", "invalid"]).unwrap(),
            nostr::prelude::Tag::parse(["p"]).unwrap(),
        ])
        .finalize(&keys)
        .unwrap();
    assert_eq!(
        recipients(&event.into()),
        BTreeSet::from([recipient, hex_recipient])
    );
}

#[test]
#[should_panic(expected = "routers installed twice")]
fn installing_twice_panics() {
    let engine = Routing::new();
    engine.install(Routers::new());
    engine.install(Routers::new());
}

/// Reports finished only when the test says so, and wakes the engine then.
#[derive(Clone)]
struct FinishingWork {
    observation: Value<RouterObservation>,
}
impl RouterWork for FinishingWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        self.observation.snapshot().as_ref().clone()
    }
    fn changes(&self) -> Option<Changes> {
        Some(self.observation.live().changes())
    }
}
#[derive(Clone, Default)]
struct Finishing(Arc<Mutex<Vec<FinishingWork>>>);
impl Router for Finishing {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        let work = FinishingWork {
            observation: Value::new(RouterObservation {
                destinations: Vec::new(),
                finished: false,
            }),
        };
        self.0.lock().unwrap().push(work.clone());
        Box::new(work)
    }
}

#[tokio::test]
async fn a_route_is_finished_only_after_routers_are_installed_and_all_say_so() {
    let alice = Keys::generate().public_key();
    let engine = Routing::new();
    let route = engine.route(read([alice]));
    assert!(!route.snapshot().finished(), "no routers installed yet");
    let finishing = Finishing::default();
    engine.install(
        Routers::new()
            .with(Include(relay("app")))
            .with(finishing.clone()),
    );
    assert!(!route.snapshot().finished(), "one router is still looking");
    let before = route.snapshot().revision();

    let work = finishing.0.lock().unwrap()[0].clone();
    work.observation
        .set(RouterObservation {
            destinations: vec![pick("late", [alice])],
            finished: true,
        })
        .unwrap();
    for _ in 0..100 {
        if route.snapshot().finished() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let state = route.snapshot();
    assert!(state.finished());
    assert_eq!(state.revision().get(), before.get() + 1);
    assert_eq!(relays(&route), vec![relay("app"), relay("late")]);
    engine.shutdown().await;
}

#[tokio::test]
async fn an_installed_empty_router_list_is_finished_at_once() {
    let engine = Routing::new();
    engine.install(Routers::new());
    let route = engine.route(read([Keys::generate().public_key()]));
    assert!(route.snapshot().finished());
    assert!(route.snapshot().destinations().is_empty());
    engine.shutdown().await;
}

struct Dropped(Arc<AtomicUsize>);
impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
struct RetainingWork {
    inner: ControlledWork,
    _dropped: Dropped,
}
impl RouterWork for RetainingWork {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation {
        self.inner.routes(earlier)
    }
    fn changes(&self) -> Option<Changes> {
        self.inner.changes()
    }
}
struct Retaining {
    inner: Controlled,
    dropped: Arc<AtomicUsize>,
}
impl Router for Retaining {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let inner = self.inner.open(request);
        drop(inner);
        let work = self.inner.0.lock().unwrap().last().unwrap().clone();
        Box::new(RetainingWork {
            inner: work,
            _dropped: Dropped(self.dropped.clone()),
        })
    }
}
#[tokio::test]
async fn final_route_release_drops_only_its_work_and_obsolete_updates_cannot_restore_it() {
    let router = Controlled::default();
    let dropped = Arc::new(AtomicUsize::new(0));
    let engine = Routing::new();
    engine.install(Routers::new().with(Retaining {
        inner: router.clone(),
        dropped: dropped.clone(),
    }));
    let alice = Keys::generate().public_key();
    let first = engine.route(read([alice]));
    let weak = first.downgrade();
    let view = first.live();
    let second = engine.route(read([alice]));
    drop(first);
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    drop(view);
    assert!(weak.upgrade().is_none());
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    router
        .work(0)
        .picks
        .set(vec![pick("obsolete", [alice])])
        .unwrap();
    refresh(&second);
    assert!(second.snapshot().destinations().is_empty());
    drop(second);
    assert_eq!(dropped.load(Ordering::SeqCst), 2);
    engine.shutdown().await;
}

struct Reenter {
    route: Route,
    wakes: Arc<AtomicUsize>,
}
impl Wake for Reenter {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        let _ = self.route.snapshot();
        self.wakes.fetch_add(1, Ordering::SeqCst);
    }
}
#[tokio::test]
async fn coalesced_router_updates_are_reread_and_route_notifications_allow_reentry() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let router = Controlled::default();
    let engine = Routing::new();
    engine.install(Routers::new().with(router.clone()));
    let route = engine.route(read([alice, bob]));
    let wakes = Arc::new(AtomicUsize::new(0));
    let waker = Waker::from(Arc::new(Reenter {
        route: route.clone(),
        wakes: wakes.clone(),
    }));
    let mut context = Context::from_waker(&waker);
    let mut live = route.live();
    let mut changed = Box::pin(live.changed());
    assert!(changed.as_mut().poll(&mut context).is_pending());
    let work = router.work(0);
    work.picks.set(vec![pick("alice", [alice])]).unwrap();
    work.picks
        .set(vec![pick("alice", [alice]), pick("bob", [bob])])
        .unwrap();
    refresh(&route);
    assert_eq!(relays(&route), vec![relay("alice"), relay("bob")]);
    assert!(wakes.load(Ordering::SeqCst) > 0);
    assert!(matches!(
        changed.as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    ));
    engine.shutdown().await;
}

#[tokio::test]
async fn router_signals_trigger_a_new_pass_without_manual_refresh() {
    let alice = Keys::generate().public_key();
    let router = Controlled::default();
    let engine = Routing::new();
    engine.install(Routers::new().with(router.clone()));
    let route = engine.route(read([alice]));
    let mut live = route.live();
    router
        .work(0)
        .picks
        .set(vec![pick("alice", [alice])])
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), live.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(relays(&route), vec![relay("alice")]);
    engine.shutdown().await;
}

struct Counted(Arc<AtomicUsize>);
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
struct HoldsSomething(#[allow(dead_code)] Counted);
impl Router for HoldsSomething {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Include(relay("held")).open(request)
    }
}
#[tokio::test]
async fn shutdown_drops_the_routers() {
    let dropped = Arc::new(AtomicUsize::new(0));
    let engine = Routing::new();
    engine.install(Routers::new().with(HoldsSomething(Counted(dropped.clone()))));
    let keep = engine.clone();
    engine.shutdown().await;
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        1,
        "routers are dropped even while engine handles remain"
    );
    drop(keep);
}

struct HeldStart {
    started: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    dropped: Arc<AtomicUsize>,
}
impl Router for HeldStart {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        if let Some(started) = self.started.lock().unwrap().take() {
            let _ = started.send(());
        }
        let (gate, signal) = &*self.gate;
        let mut released = gate.lock().unwrap();
        while !*released {
            let (next, waited) = signal
                .wait_timeout(released, Duration::from_secs(2))
                .unwrap();
            assert!(!waited.timed_out(), "test releases the held router start");
            released = next;
        }
        Box::new(RetainingWork {
            inner: ControlledWork {
                picks: Value::new(vec![Destination {
                    relay: relay("late"),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                }]),
                seen: Arc::default(),
            },
            _dropped: Dropped(self.dropped.clone()),
        })
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_during_install_waits_for_prepared_work_destruction() {
    let engine = Routing::new();
    let route = engine.route(read([Keys::generate().public_key()]));
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let dropped = Arc::new(AtomicUsize::new(0));
    let (started, receive) = tokio::sync::oneshot::channel();
    let installer = engine.clone();
    let held = HeldStart {
        started: Mutex::new(Some(started)),
        gate: gate.clone(),
        dropped: dropped.clone(),
    };
    let runtime = tokio::runtime::Handle::current();
    let install = std::thread::spawn(move || {
        let _entered = runtime.enter();
        installer.install(Routers::new().with(held))
    });
    receive.await.unwrap();
    let mut done = Box::pin(engine.shutdown());
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    assert!(done.as_mut().poll(&mut context).is_pending());
    assert!(route.live().is_closed());
    {
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
    }
    install.join().unwrap();
    tokio::time::timeout(Duration::from_secs(1), done)
        .await
        .unwrap();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(route.snapshot().destinations().is_empty());
}
