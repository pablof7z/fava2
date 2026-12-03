use super::*;
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE, Tag, Tags};
use fava_test_support::TestAccount;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn filter(authors: impl IntoIterator<Item = PublicKey>) -> FilterSnapshot {
    FilterSnapshot::new().kind(KIND_METADATA).authors(authors)
}
fn read(authors: impl IntoIterator<Item = PublicKey>) -> RouteRequest {
    RouteRequest::read([filter(authors)])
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
fn filters_on(route: &Route, relay: &RelayUrl) -> Vec<FilterSnapshot> {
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
fn routers_without_changes_need_no_runtime() {
    let engine = FavaRouting::new();
    engine.install(Routers::new().with(Include(relay("app"))));
    let route = engine.route(read([TestAccount::new("alice").public_key()]));
    assert_eq!(relays(&route), vec![relay("app")]);
}

#[tokio::test]
async fn each_router_sees_what_earlier_routers_picked_in_this_pass() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let first = Controlled::default();
    let second = Controlled::default();
    let engine = FavaRouting::new();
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
}

#[tokio::test]
async fn the_last_router_covers_only_what_nothing_earlier_covers_and_its_picks_stay() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let outbox = Controlled::default();
    let engine = FavaRouting::new();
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
}

#[tokio::test]
async fn an_included_relay_that_covers_no_one_does_not_stop_the_last_router() {
    let alice = TestAccount::new("alice").public_key();
    let engine = FavaRouting::new();
    engine.install(
        Routers::new()
            .with(Include(relay("app")))
            .with(CoverRest(relay("fallback"))),
    );
    let route = engine.route(read([alice]));
    assert_eq!(relays(&route), vec![relay("app"), relay("fallback")]);
}

#[tokio::test]
async fn reads_and_publications_follow_the_same_rules() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let tags = Tags::from_list(vec![Tag::parse(["p", bob.to_hex().as_str()]).unwrap()]);
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("hi")
        .add_tags(tags)
        .finalize(alice)
        .unwrap();
    let request = RouteRequest::publication(event);
    assert_eq!(
        recipients(request.as_publication().unwrap()),
        BTreeSet::from([bob])
    );
    let router = Controlled::default();
    let engine = FavaRouting::new();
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
}

#[tokio::test]
async fn routes_opened_before_installation_stay_empty_until_routers_arrive() {
    let engine = FavaRouting::new();
    let route = engine.route(read([TestAccount::new("alice").public_key()]));
    assert!(route.snapshot().destinations().is_empty());
    engine.install(Routers::new().with(CoverRest(relay("fallback"))));
    assert_eq!(relays(&route), vec![relay("fallback")]);
}

#[test]
fn publication_recipients_read_hex_p_tags_only() {
    let author = TestAccount::new("author").public_key();
    let recipient = TestAccount::new("recipient").public_key();
    let hex_recipient = TestAccount::new("hex-recipient").public_key();
    let ignored = TestAccount::new("ignored").public_key();
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("recipients")
        .add_tags([
            Tag::parse(["p", recipient.to_hex().as_str(), "relay", "extra"]).unwrap(),
            Tag::parse(["p", hex_recipient.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", hex_recipient.to_hex().as_str()]).unwrap(),
            Tag::parse(["P", ignored.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", "invalid"]).unwrap(),
            Tag::parse(["p"]).unwrap(),
        ])
        .finalize(author)
        .unwrap();
    assert_eq!(
        recipients(&event),
        BTreeSet::from([recipient, hex_recipient])
    );
}

#[test]
fn publication_recipients_exclude_contact_lists_and_replaceable_list_kinds() {
    let author = TestAccount::new("author").public_key();
    let recipient = TestAccount::new("recipient").public_key();
    let p_tag = Tag::parse(["p", recipient.to_hex().as_str()]).unwrap();

    for excluded_kind in [KIND_CONTACT_LIST, 10_000, 10_002, 19_999] {
        let event = EventBuilder::new()
            .kind(excluded_kind)
            .tag(p_tag.clone())
            .finalize(author)
            .unwrap();
        assert!(
            recipients(&event).is_empty(),
            "kind {excluded_kind} must exclude recipient inbox routing"
        );
    }

    for included_kind in [9_999, 20_000] {
        let event = EventBuilder::new()
            .kind(included_kind)
            .tag(p_tag.clone())
            .finalize(author)
            .unwrap();
        assert_eq!(
            recipients(&event),
            BTreeSet::from([recipient]),
            "boundary kind {included_kind} must still extract recipients"
        );
    }
}

#[test]
fn publication_recipients_allow_up_to_four_distinct_valid_pubkeys_and_skip_five_or_more() {
    let author = TestAccount::new("author").public_key();
    let keys: Vec<_> = (0..5)
        .map(|i| TestAccount::new(&format!("recipient-{i}")).public_key())
        .collect();

    let four = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .add_tags(
            keys[..4]
                .iter()
                .map(|key| Tag::parse(["p", key.to_hex().as_str()]).unwrap()),
        )
        .finalize(author)
        .unwrap();
    assert_eq!(recipients(&four), keys[..4].iter().copied().collect());

    let five = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .add_tags(
            keys.iter()
                .map(|key| Tag::parse(["p", key.to_hex().as_str()]).unwrap()),
        )
        .finalize(author)
        .unwrap();
    assert!(recipients(&five).is_empty());

    let duplicates_and_malformed = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .add_tags([
            Tag::parse(["p", keys[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", keys[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", keys[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", keys[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", keys[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", "not-hex"]).unwrap(),
            Tag::parse(["p"]).unwrap(),
        ])
        .finalize(author)
        .unwrap();
    assert_eq!(
        recipients(&duplicates_and_malformed),
        BTreeSet::from([keys[0]])
    );
}

#[test]
fn nip22_comments_include_uppercase_p_tags_counted_together_and_other_kinds_ignore_them() {
    let author = TestAccount::new("author").public_key();
    let root = TestAccount::new("root").public_key();
    let parent = TestAccount::new("parent").public_key();
    let extra: Vec<_> = (0..3)
        .map(|i| TestAccount::new(&format!("comment-extra-{i}")).public_key())
        .collect();

    let nested = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::parse(["P", root.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", parent.to_hex().as_str()]).unwrap(),
        ])
        .finalize(author)
        .unwrap();
    assert_eq!(recipients(&nested), BTreeSet::from([root, parent]));

    // Duplicate root across P and p plus 3 distinct lowercase p tags = 4 distinct (< 5).
    let four_combined_with_dup = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::parse(["P", root.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", root.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", extra[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", extra[1].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", extra[2].to_hex().as_str()]).unwrap(),
        ])
        .finalize(author)
        .unwrap();
    assert_eq!(
        recipients(&four_combined_with_dup),
        BTreeSet::from([root, extra[0], extra[1], extra[2]])
    );

    // P + 4 distinct lowercase p tags = 5 distinct (>= 5) -> empty.
    let five_combined = EventBuilder::new()
        .kind(KIND_COMMENT)
        .add_tags([
            Tag::parse(["P", root.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", parent.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", extra[0].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", extra[1].to_hex().as_str()]).unwrap(),
            Tag::parse(["p", extra[2].to_hex().as_str()]).unwrap(),
        ])
        .finalize(author)
        .unwrap();
    assert!(recipients(&five_combined).is_empty());

    // Non-comment kinds ignore uppercase P (e.g., kind:9735 zap receipt sender).
    for non_comment_kind in [KIND_TEXT_NOTE, 9735] {
        let event = EventBuilder::new()
            .kind(non_comment_kind)
            .add_tags([
                Tag::parse(["P", root.to_hex().as_str()]).unwrap(),
                Tag::parse(["p", parent.to_hex().as_str()]).unwrap(),
            ])
            .finalize(author)
            .unwrap();
        assert_eq!(
            recipients(&event),
            BTreeSet::from([parent]),
            "kind {non_comment_kind} must ignore uppercase P"
        );
    }
}

#[test]
#[should_panic(expected = "routers installed twice")]
fn installing_twice_panics() {
    let engine = FavaRouting::new();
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
    let alice = TestAccount::new("alice").public_key();
    let engine = FavaRouting::new();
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
}

#[tokio::test]
async fn an_installed_empty_router_list_is_finished_at_once() {
    let engine = FavaRouting::new();
    engine.install(Routers::new());
    let route = engine.route(read([TestAccount::new("alice").public_key()]));
    assert!(route.snapshot().finished());
    assert!(route.snapshot().destinations().is_empty());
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
    let engine = FavaRouting::new();
    engine.install(Routers::new().with(Retaining {
        inner: router.clone(),
        dropped: dropped.clone(),
    }));
    let alice = TestAccount::new("alice").public_key();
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
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let router = Controlled::default();
    let engine = FavaRouting::new();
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
}

#[tokio::test]
async fn router_signals_trigger_a_new_pass_without_manual_refresh() {
    let alice = TestAccount::new("alice").public_key();
    let router = Controlled::default();
    let engine = FavaRouting::new();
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
}

#[derive(Clone)]
struct Other;
impl Router for Other {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        unreachable!("not opened in this test")
    }
}

#[test]
fn router_returns_the_first_installed_router_of_the_type_as_a_shared_handle() {
    let first = Controlled::default();
    let second = Controlled::default();
    let engine = FavaRouting::new();
    engine.install(
        Routers::new()
            .with(Other)
            .with(first.clone())
            .with(second.clone()),
    );
    let found = engine.router::<Controlled>().expect("installed");
    assert!(Arc::ptr_eq(&found.0, &first.0));
    assert!(!Arc::ptr_eq(&found.0, &second.0));
    assert!(engine.router::<Other>().is_some());
}

#[test]
fn router_is_none_when_the_type_is_not_installed() {
    let engine = FavaRouting::new();
    engine.install(Routers::new().with(Other));
    assert!(engine.router::<Controlled>().is_none());
}

#[test]
fn router_is_none_before_install() {
    assert!(FavaRouting::new().router::<Other>().is_none());
}
