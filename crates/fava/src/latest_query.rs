//! Lazy single-entity reads: track the newest admitted event by `(created_at, id)` and project it.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_live::{Live, Value};
use fava_primitives::{Event, EventId, RelayUrl, Timestamp};
use fava_relay::ReqState;
use fava_subscriptions::{Backfill, RelayRequest};

use crate::{Session, SubscribeBuilder, Subscription};

type Mapper<T> = Arc<dyn Fn(&Event) -> Option<T> + Send + Sync>;

/// Per-relay request error fact for one relay in a [`LatestSubscription`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayReadError {
    /// The relay URL for this request.
    pub url: RelayUrl,
    /// The relay's `CLOSED` message or connection error, or `None` when healthy.
    pub message: Option<String>,
}

/// A lazy single-entity read tracking the newest admitted event by `(created_at, id)` and
/// projecting it into `T`. Nothing takes effect until [`start`](Self::start): no observation
/// opens and no relay is asked.
///
/// Made by [`SubscribeBuilder::latest`]. Unlike [`LiveQuery`](crate::LiveQuery), `T` needs no
/// `Ord` bound.
#[must_use = "a latest query does nothing until `.start()`"]
pub struct LatestQuery<T> {
    builder: SubscribeBuilder,
    mapper: Mapper<T>,
}

impl<T> Clone for LatestQuery<T> {
    fn clone(&self) -> Self {
        Self {
            builder: self.builder.clone(),
            mapper: Arc::clone(&self.mapper),
        }
    }
}

impl SubscribeBuilder {
    /// Turns this subscription description into a lazy single-entity read tracking the newest
    /// admitted event by `(created_at, id)` where `mapper` returns `Some(_)`.
    ///
    /// Nothing starts until [`LatestQuery::start`]. `T` requires no `Ord` bound.
    pub fn latest<T: Send + Sync + 'static>(
        self,
        mapper: impl Fn(&Event) -> Option<T> + Send + Sync + 'static,
    ) -> LatestQuery<T> {
        LatestQuery {
            builder: self,
            mapper: Arc::new(mapper),
        }
    }
}

impl<T: Send + Sync + 'static> LatestQuery<T> {
    /// Relays to ask in addition to the destinations routers discover. Replaces an earlier call.
    /// Ignored when [`only_on_relays`](Self::only_on_relays) is set, whatever the order.
    pub fn on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.builder = self.builder.on_relays(relays);
        self
    }

    /// The only relays to ask, and the only relays whose events this read admits. Routers are not
    /// consulted, even when the set is empty.
    pub fn only_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.builder = self.builder.only_on_relays(relays);
        self
    }

    /// Whether this read does relay work: `false` opens no REQ and reads only locally known and
    /// arriving events.
    pub fn use_relays(mut self, use_relays: bool) -> Self {
        self.builder = self.builder.use_relays(use_relays);
        self
    }

    /// Runs this read as `session` instead of the logged-in one.
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.builder = self.builder.with_session(session);
        self
    }

    /// Reads nothing stored, starting empty and receiving only later arrivals, as
    /// [`SubscribeBuilder::skip_cache`].
    pub fn skip_cache(mut self) -> Self {
        self.builder = self.builder.skip_cache();
        self
    }

    /// Ends each relay's request at that relay's `EOSE`, as [`SubscribeBuilder::close_on_eose`].
    pub fn close_on_eose(mut self) -> Self {
        self.builder = self.builder.close_on_eose();
        self
    }

    /// Skips relays whose recent check is at most `staleness` old, as
    /// [`SubscribeBuilder::accepted_staleness`].
    pub fn accepted_staleness(mut self, staleness: Duration) -> Self {
        self.builder = self.builder.accepted_staleness(staleness);
        self
    }

    /// Removes [`accepted_staleness`](Self::accepted_staleness): every relay is asked.
    pub fn without_accepted_staleness(mut self) -> Self {
        self.builder = self.builder.without_accepted_staleness();
        self
    }

    /// Whether this read's requests may share a relay `REQ` with equal ones, as
    /// [`SubscribeBuilder::groupable`].
    pub fn groupable(mut self, groupable: bool) -> Self {
        self.builder = self.builder.groupable(groupable);
        self
    }

    /// Starts the underlying subscription and returns its handle. Cached matching events are
    /// projected before this returns.
    pub fn start(self) -> LatestSubscription<T> {
        let value = Value::new(None::<T>);
        let mapper = self.mapper;
        let state = Mutex::new(LatestState::default());
        let subscription = Arc::new(
            self.builder
                .on_change({
                    let value = value.clone();
                    move |change| {
                        let mut state = state.lock().expect("latest query state poisoned");
                        for id in change.removed {
                            if let Some(created_at) = state.by_id.remove(&id) {
                                state.by_order.remove(&(created_at, id));
                            }
                        }
                        let mut best_mapped: Option<((Timestamp, EventId), T)> = None;
                        let mut current_updated = false;
                        for event in change.added_or_updated {
                            let key = (event.created_at, event.id);
                            if let Some(mapped) = (mapper)(&event) {
                                if state.current == Some(event.id) {
                                    current_updated = true;
                                }
                                state.by_id.insert(event.id, event.created_at);
                                state.by_order.insert(key, event);
                                if best_mapped
                                    .as_ref()
                                    .is_none_or(|(best_key, _)| key >= *best_key)
                                {
                                    best_mapped = Some((key, mapped));
                                }
                            } else if let Some(old_ts) = state.by_id.remove(&event.id) {
                                state.by_order.remove(&(old_ts, event.id));
                            }
                        }
                        let next_winner = state
                            .by_order
                            .last_key_value()
                            .map(|(&key, event)| (key, Arc::clone(event)));
                        let next_id = next_winner.as_ref().map(|((_, id), _)| *id);
                        if next_id != state.current || current_updated {
                            state.current = next_id;
                            let next_value = match next_winner {
                                None => None,
                                Some((key, event)) => match best_mapped {
                                    Some((mapped_key, mapped)) if mapped_key == key => Some(mapped),
                                    _ => (mapper)(&event),
                                },
                            };
                            let _ = value.set(next_value);
                        }
                    }
                })
                .start(),
        );
        let live = value.live().keep_alive(Arc::clone(&subscription));
        LatestSubscription {
            subscription,
            value,
            live,
        }
    }
}

#[derive(Default)]
struct LatestState {
    by_order: BTreeMap<(Timestamp, EventId), Arc<Event>>,
    by_id: HashMap<EventId, Timestamp>,
    current: Option<EventId>,
}

/// A started single-entity read from [`LatestQuery::start`].
///
/// Dropping this handle keeps the subscription running while any clone of [`live`](Self::live)
/// (or a view derived from it) is held. Calling [`close`](Self::close) releases relay demand
/// immediately while keeping local cache observation alive; [`stop`](Self::stop) ends both
/// immediately even while `Live` clones remain.
pub struct LatestSubscription<T> {
    subscription: Arc<Subscription>,
    value: Value<Option<T>>,
    live: Live<Option<T>>,
}

impl<T: Send + Sync + 'static> LatestSubscription<T> {
    /// Live latest projected value. Retains the underlying subscription until all clones of this
    /// `Live` (and views derived from it) are dropped, or [`stop`](Self::stop) is called.
    pub fn live(&self) -> Live<Option<T>> {
        self.live.clone()
    }

    /// The relay demand this subscription opened, live.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.subscription.requests()
    }

    /// Initial relay-read progress for a read started with [`LatestQuery::close_on_eose`].
    pub fn backfill(&self) -> Live<Backfill> {
        self.subscription.backfill()
    }

    /// Per-relay request error facts, live: each entry pairs a relay URL from [`Self::requests`]
    /// with its current error (`CLOSED` message or connection error), or `None` when healthy.
    /// Consumers apply their own error, absence, and cancellation policies on top of these facts.
    pub fn relay_errors(&self) -> Live<Vec<Arc<RelayReadError>>> {
        self.subscription
            .requests()
            .map(|requests| {
                requests
                    .iter()
                    .map(|request| {
                        let url = request.relay.url().clone();
                        request.progress.zip(&request.relay.connect_error()).map(
                            move |(progress, error)| {
                                let message = match &progress.state {
                                    ReqState::Closed(message) => Some(message.clone()),
                                    _ => error.as_ref().as_ref().map(ToString::to_string),
                                };
                                RelayReadError {
                                    url: url.clone(),
                                    message,
                                }
                            },
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .all()
    }

    /// Releases relay demand now while keeping cache observation alive. Idempotent.
    pub fn close(&self) {
        self.subscription.close();
    }

    /// Ends both relay demand and cache observation immediately, even while clones of
    /// [`live`](Self::live) remain. Idempotent, and valid after [`close`](Self::close).
    pub fn stop(&self) {
        self.subscription.stop();
        self.value.close();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::time::Duration;

    use fava_event_builder::EventBuilder;
    use fava_primitives::{Event, KIND_TEXT_NOTE, RelayUrl, Tag, Timestamp};
    use fava_relay_pools::FavaRelayPools;
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    use crate::{Backfill, Fava, Filter, PreparedRouter};

    fn relay_url(name: &str) -> RelayUrl {
        RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
    }

    struct FixedRelay(RelayUrl);

    impl fava_routing::Router for FixedRelay {
        fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
            let filters = request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default();
            Box::new(FixedRelayWork(self.0.clone(), filters))
        }
    }

    struct FixedRelayWork(RelayUrl, Vec<fava_primitives::FilterSnapshot>);

    impl fava_routing::RouterWork for FixedRelayWork {
        fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
            fava_routing::RouterObservation {
                destinations: vec![fava_routing::Destination {
                    relay: self.0.clone(),
                    filters: self.1.clone(),
                    covers: BTreeSet::new(),
                }],
                finished: true,
            }
        }
    }

    fn routed_fava(relay: &RelayUrl) -> (Fava, MockTransport) {
        let transport = MockTransport::new();
        let cache = Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ));
        let store = crate::tests::memory_publication_store();
        let pool = FavaRelayPools::builder(Arc::new(transport.clone()));
        let relay = relay.clone();
        let fava = Fava::builder(store, cache, pool)
            .routers([PreparedRouter::new(move |_| FixedRelay(relay.clone()))])
            .build()
            .unwrap();
        (fava, transport)
    }

    async fn note(author: &TestAccount, text: &str, at: u64) -> Event {
        let draft = EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content(text)
            .created_at(Timestamp::from_secs(at))
            .finalize(author.public_key())
            .unwrap();
        author.sign(draft).await
    }

    async fn wait_until(mut condition: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while !condition() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("condition did not hold within 3 seconds");
    }

    /// A projected value with intentionally NO `Ord` and NO `Clone` impl.
    #[derive(Debug, PartialEq, Eq)]
    struct NonOrdSummary {
        text: String,
    }

    #[tokio::test]
    async fn latest_query_is_lazy_until_start() {
        let relay = relay_url("lazy");
        let (fava, transport) = routed_fava(&relay);
        let alice = TestAccount::new("latest-lazy");

        let query = fava
            .subscribe(
                Filter::new()
                    .kinds(KIND_TEXT_NOTE)
                    .authors(alice.public_key()),
            )
            .latest(|event| {
                Some(NonOrdSummary {
                    text: event.content.clone(),
                })
            });

        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(fava.subscriptions_open(), 0);
        assert!(transport.reqs().is_empty());

        let sub = query.start();
        wait_until(|| !transport.reqs().is_empty()).await;
        assert_eq!(fava.subscriptions_open(), 1);
        sub.stop();
        wait_until(|| fava.subscriptions_open() == 0).await;
    }

    #[tokio::test]
    async fn latest_tracks_newest_ignores_unmappable_and_falls_back_on_deletion() {
        let fava = crate::tests::quiet_fava();
        let alice = TestAccount::new("latest-order");

        let sub = fava
            .subscribe(
                Filter::new()
                    .kinds(KIND_TEXT_NOTE)
                    .authors(alice.public_key()),
            )
            .use_relays(false)
            .latest(|event| {
                if event.content == "skip" {
                    None
                } else {
                    Some(NonOrdSummary {
                        text: event.content.clone(),
                    })
                }
            })
            .start();
        let live = sub.live();
        assert_eq!(*live.snapshot(), None);

        let target = relay_url("target");
        let e1 = note(&alice, "first", 10).await;
        fava.publish(e1.clone())
            .only_on_relays([target.clone()])
            .start()
            .unwrap();
        wait_until(|| {
            *live.snapshot()
                == Some(NonOrdSummary {
                    text: "first".to_owned(),
                })
        })
        .await;

        // Older event does not displace newer winner, and emits no spurious change.
        let rev_before_older = live.revision();
        let e0 = note(&alice, "older", 5).await;
        fava.publish(e0.clone())
            .only_on_relays([target.clone()])
            .start()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(live.revision(), rev_before_older);
        assert_eq!(
            *live.snapshot(),
            Some(NonOrdSummary {
                text: "first".to_owned()
            })
        );

        // Unmappable newer event is ignored.
        let e_skip = note(&alice, "skip", 30).await;
        fava.publish(e_skip)
            .only_on_relays([target.clone()])
            .start()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(live.revision(), rev_before_older);

        // Newer mappable event replaces winner.
        let e2 = note(&alice, "second", 20).await;
        fava.publish(e2.clone())
            .only_on_relays([target.clone()])
            .start()
            .unwrap();
        wait_until(|| {
            *live.snapshot()
                == Some(NonOrdSummary {
                    text: "second".to_owned(),
                })
        })
        .await;

        // Deleting the winner falls back to next-newest remaining matched event (`e1`, not `e0`).
        let del_e2 = author_delete(&alice, &[e2.id], 25).await;
        fava.publish(del_e2)
            .only_on_relays([target.clone()])
            .start()
            .unwrap();
        wait_until(|| {
            *live.snapshot()
                == Some(NonOrdSummary {
                    text: "first".to_owned(),
                })
        })
        .await;

        // Deleting remaining matched events returns `None`.
        let del_rest = author_delete(&alice, &[e1.id, e0.id], 26).await;
        fava.publish(del_rest)
            .only_on_relays([target])
            .start()
            .unwrap();
        wait_until(|| live.snapshot().is_none()).await;
    }

    async fn author_delete(
        author: &TestAccount,
        targets: &[fava_primitives::EventId],
        at: u64,
    ) -> Event {
        let mut draft = EventBuilder::new()
            .kind(5)
            .created_at(Timestamp::from_secs(at));
        for target in targets {
            draft = draft.tag(Tag::event(*target));
        }
        let unsigned = draft.finalize(author.public_key()).unwrap();
        author.sign(unsigned).await
    }

    #[tokio::test]
    async fn dropping_latest_subscription_keeps_alive_via_live_and_stop_releases_immediately() {
        let relay = relay_url("lifetime");
        let (fava, _transport) = routed_fava(&relay);
        let alice = TestAccount::new("latest-life");

        // Drop handle while holding derived view -> stays open until view drops.
        let derived = {
            let sub = fava
                .subscribe(
                    Filter::new()
                        .kinds(KIND_TEXT_NOTE)
                        .authors(alice.public_key()),
                )
                .latest(|event| Some(event.content.clone()))
                .start();
            sub.live().map(|v| v.clone())
        };
        assert_eq!(fava.subscriptions_open(), 1);
        let e1 = note(&alice, "alive", 10).await;
        fava.publish(e1).start().unwrap();
        wait_until(|| *derived.snapshot() == Some("alive".to_owned())).await;

        drop(derived);
        wait_until(|| fava.subscriptions_open() == 0).await;

        // Explicit `close()` releases relay demand while keeping local observation alive.
        let sub = fava
            .subscribe(
                Filter::new()
                    .kinds(KIND_TEXT_NOTE)
                    .authors(alice.public_key()),
            )
            .latest(|event| Some(event.content.clone()))
            .start();
        let live = sub.live();
        wait_until(|| !sub.requests().snapshot().is_empty()).await;
        sub.close();
        wait_until(|| sub.requests().snapshot().is_empty()).await;
        assert_eq!(fava.subscriptions_open(), 1);
        let e2 = note(&alice, "after-close", 20).await;
        fava.publish(e2).start().unwrap();
        wait_until(|| *live.snapshot() == Some("after-close".to_owned())).await;

        // Explicit `stop()` ends observation immediately even while `live` is still held.
        sub.stop();
        wait_until(|| fava.subscriptions_open() == 0).await;
        assert!(live.is_closed());
        let e3 = note(&alice, "after-stop", 30).await;
        fava.publish(e3).start().unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(*live.snapshot(), Some("after-close".to_owned()));
    }

    #[tokio::test]
    async fn latest_query_chains_relays_skip_cache_session_and_close_on_eose() {
        let routed = relay_url("routed");
        let exclusive = relay_url("exclusive");
        let (fava, transport) = routed_fava(&routed);
        let alice = TestAccount::new("latest-opts");

        // Seed cache locally (on `routed`).
        let cached = note(&alice, "cached", 10).await;
        fava.publish(cached)
            .only_on_relays([routed.clone()])
            .start()
            .unwrap();

        let sub = fava
            .subscribe(
                Filter::new()
                    .kinds(KIND_TEXT_NOTE)
                    .authors(alice.public_key()),
            )
            .latest(|event| Some(event.content.clone()))
            .only_on_relays([exclusive.clone()])
            .with_session(alice.public_key())
            .skip_cache()
            .close_on_eose()
            .start();

        // `skip_cache` starts empty despite cached event.
        assert_eq!(*sub.live().snapshot(), None);

        // `only_on_relays` asks only `exclusive`, never `routed`, and completes backfill on EOSE.
        wait_until(|| *sub.backfill().snapshot() == Backfill::Complete).await;
        let reqs = transport.reqs();
        assert!(!reqs.is_empty());
        assert!(reqs.iter().all(|(url, _, _)| *url == exclusive));
    }
}
