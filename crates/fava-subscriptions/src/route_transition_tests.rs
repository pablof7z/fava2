//! Controlled route-owner interleavings; router callbacks are real foreign
//! calls, with no scheduler delays or new production hooks.
use super::*;
use fava_event_store_memory::MemoryEventStore;
use fava_queries::RoutedRead;
use fava_routing::{DestinationProposal, RouteContribution, Router};
use nostr::prelude::Kind;
use std::sync::mpsc;
use std::time::Duration;

type Action = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Checkpoints {
    reads: Mutex<Option<Action>>,
    choose: Mutex<Option<Action>>,
}

struct ControlledRouter(Arc<Checkpoints>);

impl Router for ControlledRouter {
    type Input = Event;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<Event>> {
        let action = self.0.reads.lock().unwrap().take();
        if let Some(action) = action {
            action();
        }
        Vec::new()
    }

    fn choose(&self, _: &RouteRequest, _: &[QueryResult<Event>]) -> RouteContribution {
        let action = self.0.choose.lock().unwrap().take();
        if let Some(action) = action {
            action();
        }
        RouteContribution::ordinary([DestinationProposal::new(
            "wss://selected.example".parse().unwrap(),
            DestinationReason::App,
        )])
    }
}

fn request(kind: Kind) -> RouteRequest {
    RouteRequest::read([Filter::new().kind(kind)], &RoutedRead::default())
}

fn fixture() -> (
    Subscriptions<MemoryEventStore>,
    Arc<RouteRegistration<MemoryEventStore, SystemClock>>,
    Arc<Checkpoints>,
) {
    let subscriptions = Subscriptions::new(Events::new(MemoryEventStore::new()).unwrap());
    let checkpoints = Arc::new(Checkpoints::default());
    let route = RouteRegistration::new(
        &subscriptions.owner.upgrade().unwrap(),
        Routers::new().with(ControlledRouter(Arc::clone(&checkpoints))),
        request(Kind::Metadata),
        RouteId::new(9),
    );
    (subscriptions, route, checkpoints)
}

#[test]
fn equal_replacement_cannot_reinstall_work_after_reentrant_close() {
    let (_subscriptions, route, checkpoints) = fixture();
    let before = route.value.snapshot();
    let held_view = Arc::clone(&route).handle().live();
    let closing = Arc::downgrade(&route);
    *checkpoints.choose.lock().unwrap() = Some(Box::new(move || {
        closing.upgrade().unwrap().close_route();
    }));
    let worker = Arc::clone(&route);
    let (sent, done) = mpsc::sync_channel(1);
    let thread = std::thread::spawn(move || {
        sent.send(worker.replace_request(request(Kind::Metadata)))
            .unwrap();
    });
    assert!(matches!(
        done.recv_timeout(Duration::from_secs(1)).unwrap(),
        Err(RouteFailure::OwnerClosed)
    ));
    thread.join().unwrap();
    assert!(held_view.is_closed());
    assert_eq!(*held_view.snapshot(), *before);
    let transition = route.transition.lock().unwrap();
    assert!(transition.closed);
    assert!(transition.pending.is_none());
    assert!(transition.work.is_none());
    assert!(transition.acquired.is_empty());
    assert!(transition.observers.is_empty());
}

#[test]
fn a_newer_replacement_commits_while_older_preparation_is_held() {
    let (_subscriptions, route, checkpoints) = fixture();
    let original_id = route.value.snapshot().id();
    let (entered, waiting) = mpsc::sync_channel(1);
    let (release, released) = mpsc::sync_channel(1);
    *checkpoints.reads.lock().unwrap() = Some(Box::new(move || {
        entered.send(()).unwrap();
        released.recv_timeout(Duration::from_secs(1)).unwrap();
    }));
    let first = Arc::clone(&route);
    let (sent, done) = mpsc::sync_channel(1);
    let thread = std::thread::spawn(move || {
        sent.send(first.replace_request(request(Kind::TextNote)))
            .unwrap();
    });
    waiting.recv_timeout(Duration::from_secs(1)).unwrap();
    route.replace_request(request(Kind::ContactList)).unwrap();
    let newest = route.value.snapshot();
    assert_eq!(newest.id(), original_id);
    assert_eq!(
        newest.destinations()[0].filters(),
        &[Filter::new().kind(Kind::ContactList)]
    );
    release.send(()).unwrap();
    assert!(matches!(
        done.recv_timeout(Duration::from_secs(1)).unwrap(),
        Err(RouteFailure::OwnerClosed)
    ));
    thread.join().unwrap();
    assert_eq!(*route.value.snapshot(), *newest);
    assert_eq!(route.acquired_destinations(), newest.destinations());
}

#[test]
fn router_calculation_can_reenter_replacement_without_authorizing_its_outer_result() {
    let (_subscriptions, route, checkpoints) = fixture();
    let nested = Arc::downgrade(&route);
    *checkpoints.choose.lock().unwrap() = Some(Box::new(move || {
        nested
            .upgrade()
            .unwrap()
            .replace_request(request(Kind::ContactList))
            .unwrap();
    }));
    let worker = Arc::clone(&route);
    let (sent, done) = mpsc::sync_channel(1);
    let thread = std::thread::spawn(move || {
        sent.send(worker.replace_request(request(Kind::TextNote)))
            .unwrap();
    });
    assert!(matches!(
        done.recv_timeout(Duration::from_secs(1)).unwrap(),
        Err(RouteFailure::OwnerClosed)
    ));
    thread.join().unwrap();
    assert_eq!(
        route.value.snapshot().destinations()[0].filters(),
        &[Filter::new().kind(Kind::ContactList)]
    );
}

struct RetiringInput(Arc<Mutex<Option<Action>>>);

impl Drop for RetiringInput {
    fn drop(&mut self) {
        let action = self.0.lock().unwrap().take();
        if let Some(action) = action {
            action();
        }
    }
}

struct RetiringRouter(Mutex<Option<Query<RetiringInput>>>);

impl Router for RetiringRouter {
    type Input = RetiringInput;

    fn reads(&self, _: &RouteRequest) -> Vec<Query<RetiringInput>> {
        self.0.lock().unwrap().take().into_iter().collect()
    }

    fn choose(&self, _: &RouteRequest, _: &[QueryResult<RetiringInput>]) -> RouteContribution {
        RouteContribution::ordinary([DestinationProposal::new(
            "wss://selected.example".parse().unwrap(),
            DestinationReason::App,
        )])
    }
}

#[tokio::test]
async fn retired_support_payload_destructor_can_close_its_route() {
    let subscriptions = Subscriptions::new(Events::new(MemoryEventStore::new()).unwrap());
    let on_drop = Arc::new(Mutex::new(None));
    let query = Query::live(Value::new(RetiringInput(Arc::clone(&on_drop))).live());
    let route = RouteRegistration::new(
        &subscriptions.owner.upgrade().unwrap(),
        Routers::new().with(RetiringRouter(Mutex::new(Some(query)))),
        request(Kind::Metadata),
        RouteId::new(10),
    );
    let closing = Arc::downgrade(&route);
    let (sent, retired) = mpsc::sync_channel(1);
    *on_drop.lock().unwrap() = Some(Box::new(move || {
        closing.upgrade().unwrap().close_route();
        sent.send(()).unwrap();
    }));
    let worker = Arc::clone(&route);
    let (sent, done) = mpsc::sync_channel(1);
    let thread = std::thread::spawn(move || {
        sent.send(worker.replace_request(request(Kind::ContactList)))
            .unwrap();
    });
    retired
        .recv_timeout(Duration::from_secs(1))
        .expect("retired payload reentered route closure");
    assert!(done.recv_timeout(Duration::from_secs(1)).unwrap().is_ok());
    thread.join().unwrap();
    assert!(route.value.is_closed());
    assert!(route.transition.lock().unwrap().work.is_none());
    subscriptions.shutdown().await;
}
