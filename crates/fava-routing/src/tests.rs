use super::*;
use nostr::prelude::Keys;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn read(authors: impl IntoIterator<Item = PublicKey>) -> RouteRequest {
    RouteRequest::read(
        [Filter::new().kind(Kind::Metadata).authors(authors)],
        &RoutedRead::default(),
    )
}
type Outputs = Arc<Mutex<Vec<(RoutePortion, Value<RouterOutput>)>>>;
struct Controlled(Outputs);
impl Router for Controlled {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput> {
        let value = Value::new(RouterOutput::new([], InitialCheck::Checking));
        let live = value.live();
        self.0.lock().unwrap().push((portion.clone(), value));
        live
    }
}
struct Static(Vec<RelayUrl>);
impl Router for Static {
    fn request(&self, _: &RoutePortion) -> Live<RouterOutput> {
        RouterOutput::fixed(self.0.clone())
    }
}

#[test]
fn immutable_router_results_need_no_background_runtime_and_owner_drop_closes_views() {
    let engine = Routing::new();
    engine
        .install(Routers::new().with(Static(vec![relay("static")])))
        .unwrap();
    let route = engine.route(read([Keys::generate().public_key()]));
    assert_eq!(route.snapshot().destinations().len(), 1);
    drop(engine);
    assert!(route.live().is_closed());
    assert_eq!(route.snapshot().destinations().len(), 1);
}
fn output(outputs: &Outputs, person: PublicKey) -> Value<RouterOutput> {
    outputs
        .lock()
        .unwrap()
        .iter()
        .find(|(portion, _)| match portion {
            RoutePortion::Read(read) => read.filters().iter().any(|filter| {
                filter
                    .authors
                    .as_ref()
                    .is_some_and(|authors| authors.contains(&person))
            }),
            RoutePortion::Publication {
                person: current, ..
            } => *current == person,
        })
        .unwrap()
        .1
        .clone()
}
fn refresh(route: &Route) {
    route.registration.upgrade().unwrap().refresh();
}
fn has(route: &Route, relay: &RelayUrl, person: PublicKey) -> bool {
    route.snapshot().destinations().iter().any(|destination| {
        destination.relay() == relay
            && destination
                .filters()
                .iter()
                .any(|filter| filter.authors == Some(BTreeSet::from([person])))
    })
}

#[tokio::test]
async fn staggered_checks_recover_per_person_and_keep_acquired_fallback() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let first = Outputs::default();
    let second = Outputs::default();
    let engine = Routing::new();
    engine
        .install(
            Routers::new()
                .with(Controlled(first.clone()))
                .with(Controlled(second.clone()))
                .fallback(Static(vec![relay("fallback")])),
        )
        .unwrap();
    let route = engine.route(read([alice, bob]));
    output(&first, alice)
        .set(RouterOutput::new([relay("alice")], InitialCheck::Checking))
        .unwrap();
    output(&first, bob)
        .set(RouterOutput::new([], InitialCheck::Succeeded))
        .unwrap();
    refresh(&route);
    assert!(has(&route, &relay("alice"), alice));
    assert!(
        !has(&route, &relay("fallback"), bob),
        "another ordinary check is still pending"
    );
    output(&second, bob)
        .set(RouterOutput::new([], InitialCheck::Failed))
        .unwrap();
    refresh(&route);
    assert!(
        !has(&route, &relay("fallback"), bob),
        "failed is not successfully empty"
    );
    output(&second, bob)
        .set(RouterOutput::new([], InitialCheck::Succeeded))
        .unwrap();
    refresh(&route);
    assert!(has(&route, &relay("fallback"), bob));
    output(&first, bob)
        .set(RouterOutput::new([relay("bob")], InitialCheck::Succeeded))
        .unwrap();
    refresh(&route);
    assert!(has(&route, &relay("fallback"), bob));
    assert!(has(&route, &relay("bob"), bob));
    engine.shutdown().await;
    assert!(route.live().is_closed());
    assert_eq!(route.snapshot().destinations().len(), 3);
}

#[tokio::test]
async fn publication_author_and_recipient_have_independent_successful_empty_gate() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let outputs = Outputs::default();
    let engine = Routing::new();
    engine
        .install(
            Routers::new()
                .with(Controlled(outputs.clone()))
                .fallback(Static(vec![relay("fallback")])),
        )
        .unwrap();
    let route = engine.route(RouteRequest::publication(
        alice,
        Kind::TextNote,
        Tags::default(),
        [bob],
    ));
    assert_eq!(outputs.lock().unwrap().len(), 2);
    assert!(matches!(
        outputs.lock().unwrap()[0].0,
        RoutePortion::Publication {
            role: PublicationRole::Author,
            ..
        }
    ));
    output(&outputs, alice)
        .set(RouterOutput::new(
            [relay("author")],
            InitialCheck::Succeeded,
        ))
        .unwrap();
    output(&outputs, bob)
        .set(RouterOutput::new([], InitialCheck::Failed))
        .unwrap();
    refresh(&route);
    assert_eq!(
        route
            .snapshot()
            .destinations()
            .iter()
            .map(|destination| destination.relay().clone())
            .collect::<Vec<_>>(),
        vec![relay("author")]
    );
    output(&outputs, bob)
        .set(RouterOutput::new([], InitialCheck::Succeeded))
        .unwrap();
    refresh(&route);
    assert_eq!(route.snapshot().destinations().len(), 2);
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.filters().is_empty())
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn unconfigured_is_not_installed_empty_and_install_is_once() {
    let engine = Routing::new();
    let route = engine.route(read([Keys::generate().public_key()]));
    assert!(route.snapshot().destinations().is_empty());
    engine
        .install(Routers::new().fallback(Static(vec![relay("fallback")])))
        .unwrap();
    assert_eq!(route.snapshot().destinations().len(), 1);
    assert_eq!(
        engine.install(Routers::new()),
        Err(InstallError::AlreadyInstalled)
    );
    engine.shutdown().await;
    assert_eq!(engine.install(Routers::new()), Err(InstallError::Closed));
}

#[tokio::test]
async fn selections_are_bounded_additive_and_limited_filters_indivisible() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let filter = Filter::new().authors([alice, bob]).limit(3);
    let outputs = Outputs::default();
    let engine = Routing::new();
    engine
        .install(Routers::new().with(Controlled(outputs.clone())))
        .unwrap();
    let route = engine.route(RouteRequest::read([filter.clone()], &RoutedRead::default()));
    assert_eq!(outputs.lock().unwrap().len(), 1);
    let value = outputs.lock().unwrap()[0].1.clone();
    value
        .set(RouterOutput::new(
            [relay("b"), relay("c"), relay("d")],
            InitialCheck::Succeeded,
        ))
        .unwrap();
    refresh(&route);
    assert_eq!(route.snapshot().destinations().len(), 2);
    let before = route.snapshot();
    value
        .set(RouterOutput::new(
            [relay("a"), relay("b"), relay("c"), relay("d")],
            InitialCheck::Succeeded,
        ))
        .unwrap();
    refresh(&route);
    assert_eq!(before.destinations(), route.snapshot().destinations());
    assert!(
        before
            .destinations()
            .iter()
            .all(|destination| destination.filters() == [filter.clone()])
    );
    engine.shutdown().await;
}

struct Dropped(Arc<AtomicUsize>);
impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
struct Retaining {
    outputs: Outputs,
    dropped: Arc<AtomicUsize>,
}
impl Router for Retaining {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput> {
        let value = Value::new(RouterOutput::new([], InitialCheck::Checking));
        let view = value
            .live()
            .retain_registration(Arc::new(Dropped(self.dropped.clone())));
        self.outputs.lock().unwrap().push((portion.clone(), value));
        view
    }
}
#[tokio::test]
async fn final_route_release_destroys_only_its_request_and_obsolete_updates_cannot_restore_it() {
    let outputs = Outputs::default();
    let dropped = Arc::new(AtomicUsize::new(0));
    let engine = Routing::new();
    engine
        .install(Routers::new().with(Retaining {
            outputs: outputs.clone(),
            dropped: dropped.clone(),
        }))
        .unwrap();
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
    outputs.lock().unwrap()[0]
        .1
        .set(RouterOutput::new(
            [relay("obsolete")],
            InitialCheck::Succeeded,
        ))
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
    let outputs = Outputs::default();
    let engine = Routing::new();
    engine
        .install(
            Routers::new()
                .with(Controlled(outputs.clone()))
                .fallback(Static(vec![relay("fallback")])),
        )
        .unwrap();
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
    output(&outputs, alice)
        .set(RouterOutput::new([relay("alice")], InitialCheck::Succeeded))
        .unwrap();
    output(&outputs, bob)
        .set(RouterOutput::new([], InitialCheck::Succeeded))
        .unwrap();
    refresh(&route);
    assert!(has(&route, &relay("alice"), alice));
    assert!(has(&route, &relay("fallback"), bob));
    assert!(wakes.load(Ordering::SeqCst) > 0);
    assert!(matches!(
        changed.as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    ));
    engine.shutdown().await;
}

struct HeldStart {
    started: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    output: Value<RouterOutput>,
    dropped: Arc<AtomicUsize>,
}
impl Router for HeldStart {
    fn request(&self, _: &RoutePortion) -> Live<RouterOutput> {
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
        self.output
            .live()
            .retain_registration(Arc::new(Dropped(self.dropped.clone())))
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_during_install_waits_for_prepared_request_destruction() {
    let engine = Routing::new();
    let route = engine.route(read([Keys::generate().public_key()]));
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let dropped = Arc::new(AtomicUsize::new(0));
    let output = Value::new(RouterOutput::new([relay("late")], InitialCheck::Succeeded));
    let (started, receive) = tokio::sync::oneshot::channel();
    let installer = engine.clone();
    let held = HeldStart {
        started: Mutex::new(Some(started)),
        gate: gate.clone(),
        output,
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
    assert_eq!(install.join().unwrap(), Ok(()));
    tokio::time::timeout(Duration::from_secs(1), done)
        .await
        .unwrap();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(route.snapshot().destinations().is_empty());
}
