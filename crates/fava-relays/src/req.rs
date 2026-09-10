//! Relay-local REQ ownership: independent consumers, pending compilation,
//! immutable providers, and explicit protocol cleanup. No socket policy.

use super::*;
use tokio::time::Instant;

const GROUP_WINDOW: Duration = Duration::from_millis(20);

pub(super) struct ReadGroups {
    share: bool,
    groups: Mutex<Vec<Weak<ReadGroup>>>,
}

struct GroupState {
    filters: Arc<[Filter]>,
    consumers: BTreeMap<OperationId, Arc<[Filter]>>,
    sealed: bool,
    submitted: bool,
    closed: bool,
}

pub(super) struct ReadGroup {
    pub(super) operation: Arc<Control<RelayReadState>>,
    pub(super) deadline: Instant,
    relay: RelayUrl,
    state: Mutex<GroupState>,
    connection: Arc<ConnectionRegistration>,
}

pub(super) struct ReadClaim {
    group: Arc<ReadGroup>,
    pub(super) registration: Arc<ReadRegistration>,
}

pub(super) struct ReadRegistration {
    group: Weak<ReadGroup>,
    id: OperationId,
    released: AtomicBool,
}

pub(super) fn initial_state(
    id: OperationId,
    relay: RelayUrl,
    filters: Arc<[Filter]>,
) -> RelayReadState {
    RelayReadState {
        id,
        relay,
        filters: Arc::clone(&filters),
        provider: id,
        provider_filters: filters,
        attempt: 0,
        phase: RelayReadPhase::Pending,
        current_response: RelayReadResponse::default(),
        previous_attempt: None,
        processed_initial_response: None,
        last_interruption: None,
    }
}

impl ReadGroups {
    pub(super) fn new(share: bool) -> Self {
        Self {
            share,
            groups: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn acquire(
        &self,
        runtime: Arc<Runtime>,
        relay: RelayUrl,
        id: OperationId,
        filters: Arc<[Filter]>,
    ) -> ReadClaim {
        let mut groups = self.groups.lock().expect("REQ registry poisoned");
        groups.retain(|group| group.strong_count() != 0);
        if self.share {
            // Prefer already-sealed coverage. Only an unsealed pending provider
            // may grow, and admission itself honors the original deadline even
            // if the timer task has not been scheduled yet.
            for sealed in [true, false] {
                for group in groups.iter().filter_map(Weak::upgrade) {
                    if group.relay == relay && group.admit(id, &filters, sealed) {
                        return ReadClaim::new(group, id);
                    }
                }
            }
        }
        let connection = runtime
            .connections
            .read(Arc::clone(&runtime), relay.clone(), id);
        let (cancel, receiver) = watch::channel(false);
        let group = Arc::new(ReadGroup {
            operation: Arc::new(Control {
                value: Value::new(initial_state(id, relay.clone(), Arc::clone(&filters))),
                cancel,
                demand: OperationDemand::None,
            }),
            deadline: Instant::now() + GROUP_WINDOW,
            relay: relay.clone(),
            state: Mutex::new(GroupState {
                filters: Arc::clone(&filters),
                consumers: BTreeMap::from([(id, filters)]),
                sealed: false,
                submitted: false,
                closed: false,
            }),
            connection: connection.registration(),
        });
        groups.push(Arc::downgrade(&group));
        drop(groups);
        runtime.tasks.spawn(run_read(
            Arc::clone(&runtime),
            Arc::clone(&group),
            receiver,
            relay,
            connection,
        ));
        ReadClaim::new(group, id)
    }
}

impl ReadGroup {
    fn admit(&self, id: OperationId, filters: &Arc<[Filter]>, sealed: bool) -> bool {
        let mut state = self.state.lock().expect("REQ group poisoned");
        if Instant::now() >= self.deadline {
            state.sealed = true;
        }
        if state.closed || state.sealed != sealed {
            return false;
        }
        if state.sealed {
            if !covers(&state.filters, filters) {
                return false;
            }
        } else {
            let Some(merged) = merge(&state.filters, filters) else {
                return false;
            };
            state.filters = merged.into();
        }
        state.consumers.insert(id, Arc::clone(filters));
        true
    }

    pub(super) fn seal(&self) -> Arc<[Filter]> {
        let mut state = self.state.lock().expect("REQ group poisoned");
        state.sealed = true;
        Arc::clone(&state.filters)
    }

    /// Admission and last-consumer withdrawal serialize on this owner, not on
    /// the physical socket. The generic claim then enforces write ordering.
    pub(super) fn submit(&self) -> bool {
        let mut state = self.state.lock().expect("REQ group poisoned");
        if state.closed {
            return false;
        }
        state.submitted = true;
        true
    }

    fn release(&self, id: OperationId) {
        let retire = {
            let mut state = self.state.lock().expect("REQ group poisoned");
            state.consumers.remove(&id);
            if !state.sealed && Instant::now() < self.deadline {
                // Pending membership may shrink; a sealed/sent provider never
                // changes, even when only a narrow consumer remains.
                if let Some(first) = state.consumers.values().next() {
                    let mut filters = first.to_vec();
                    for demand in state.consumers.values().skip(1) {
                        for filter in demand.iter() {
                            if let Some(merged) = merge(&filters, std::slice::from_ref(filter)) {
                                filters = merged;
                            } else {
                                filters.push(filter.clone());
                            }
                        }
                    }
                    state.filters = filters.into();
                }
            }
            if state.consumers.is_empty() && !state.closed {
                state.closed = true;
                Some(state.submitted)
            } else {
                None
            }
        };
        if let Some(submitted) = retire {
            self.finalize(submitted);
        }
    }

    pub(super) fn retire(&self) {
        let submitted = {
            let mut state = self.state.lock().expect("REQ group poisoned");
            if state.closed {
                return;
            }
            state.closed = true;
            state.submitted
        };
        self.finalize(submitted);
    }

    fn finalize(&self, submitted: bool) {
        let finalizer = submitted.then(|| OutboundFrame::Close {
            subscription_id: format!("fava-{}", self.operation.value.snapshot().provider.get()),
        });
        // Typed protocol data, no callback under the connection lock. If the
        // socket has other claims, CLOSE follows any started REQ write; at zero
        // demand connectivity can instead tear down the whole socket.
        self.connection.release_with(finalizer);
        self.operation.stop();
    }
}

impl ReadClaim {
    fn new(group: Arc<ReadGroup>, id: OperationId) -> Self {
        let registration = Arc::new(ReadRegistration {
            group: Arc::downgrade(&group),
            id,
            released: AtomicBool::new(false),
        });
        Self {
            group,
            registration,
        }
    }

    pub(super) fn snapshot(&self, id: OperationId, filters: Arc<[Filter]>) -> RelayReadState {
        let mut state = self.group.operation.value.snapshot().as_ref().clone();
        state.id = id;
        state.filters = filters;
        state
    }
}

impl ReadRegistration {
    pub(super) fn release(&self) {
        if !self.released.swap(true, Ordering::AcqRel)
            && let Some(group) = self.group.upgrade()
        {
            group.release(self.id);
        }
    }
}

impl Drop for ReadClaim {
    fn drop(&mut self) {
        self.registration.release();
    }
}

pub(super) async fn observe(
    runtime: Arc<Runtime>,
    operation: Arc<Control<RelayReadState>>,
    mut cancelled: watch::Receiver<bool>,
    filters: Arc<[Filter]>,
    claim: ReadClaim,
) {
    let id = operation.value.snapshot().id;
    let mut changes = claim.group.operation.value.live().changes();
    loop {
        let state = claim.snapshot(id, Arc::clone(&filters));
        let ended = matches!(state.phase, RelayReadPhase::Ended(_));
        let _ = operation.value.set(state);
        if ended {
            break;
        }
        tokio::select! {
            biased;
            _ = wait_cancel(&mut cancelled) => {
                finish_read(&operation.value, cancelled_read_end(&runtime));
                break;
            }
            _ = changes.changed() => {}
        }
    }
    drop(claim);
    operation.value.close();
}

fn same_author_family(left: &Filter, right: &Filter) -> bool {
    if left.limit.is_some()
        || right.limit.is_some()
        || left
            .authors
            .as_ref()
            .is_none_or(|authors| authors.is_empty())
        || right
            .authors
            .as_ref()
            .is_none_or(|authors| authors.is_empty())
    {
        return false;
    }
    let mut left = left.clone();
    let mut right = right.clone();
    left.authors = None;
    right.authors = None;
    left == right
}

fn filter_covers(provider: &Filter, consumer: &Filter) -> bool {
    provider == consumer
        || (same_author_family(provider, consumer)
            && consumer
                .authors
                .as_ref()
                .expect("finite authors")
                .is_subset(provider.authors.as_ref().expect("finite authors")))
}

fn covers(provider: &[Filter], consumer: &[Filter]) -> bool {
    if provider.is_empty() || consumer.is_empty() {
        return provider == consumer;
    }
    consumer.iter().all(|filter| {
        provider
            .iter()
            .any(|offered| filter_covers(offered, filter))
    })
}

fn merge(provider: &[Filter], consumer: &[Filter]) -> Option<Vec<Filter>> {
    if provider.is_empty() || consumer.is_empty() {
        return (provider == consumer).then(|| provider.to_vec());
    }
    let mut result = provider.to_vec();
    for filter in consumer {
        if result.iter().any(|offered| filter_covers(offered, filter)) {
            continue;
        }
        let offered = result
            .iter_mut()
            .find(|offered| same_author_family(offered, filter))?;
        offered.authors.as_mut().expect("finite authors").extend(
            filter
                .authors
                .as_ref()
                .expect("finite authors")
                .iter()
                .copied(),
        );
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel_transport::ChannelTransport;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Timestamp};

    struct Accept;
    impl EventAcceptor for Accept {
        fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
            Box::pin(async { EventAcceptance::Accepted })
        }
    }

    fn relay() -> RelayUrl {
        "wss://grouping.example".parse().unwrap()
    }
    fn profile(author: PublicKey) -> Filter {
        Filter::new().kind(Kind::Metadata).author(author)
    }
    fn event() -> Event {
        EventBuilder::new(Kind::TextNote, "connection witness")
            .finalize(&Keys::generate())
            .unwrap()
    }
    async fn receiving(read: &RelayRead) {
        let mut changes = read.live().changes();
        while read.snapshot().phase != RelayReadPhase::Receiving {
            changes.changed().await.unwrap();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn connected_five_ms_claims_compile_at_original_deadline_and_release_independently() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let start = Instant::now();
        let first = relays.read(relay(), [profile(alice)]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let keep = relays.send(relay(), event());
        let connected = connection.writes.recv().await.unwrap();
        assert!(matches!(connected.frame, OutboundFrame::Event { .. }));
        connected.complete();
        assert_eq!(Instant::now() - start, Duration::ZERO);
        tokio::time::advance(Duration::from_millis(5)).await;
        let second = relays.read(relay(), [profile(bob)]);
        assert_ne!(first.id(), second.id());
        assert_eq!(first.snapshot().provider, second.snapshot().provider);
        let req = connection.writes.recv().await.unwrap();
        assert_eq!(Instant::now() - start, GROUP_WINDOW);
        assert_eq!(
            req.frame,
            OutboundFrame::Req {
                subscription_id: format!("fava-{}", first.snapshot().provider.get()),
                filters: vec![Filter::new().kind(Kind::Metadata).authors([alice, bob])],
            }
        );
        req.complete();
        receiving(&first).await;
        receiving(&second).await;
        assert_eq!(&*first.snapshot().filters, &[profile(alice)]);
        assert_eq!(&*second.snapshot().filters, &[profile(bob)]);
        drop(first);
        let witness = relays.send(relay(), event());
        let next = connection.writes.recv().await.unwrap();
        assert!(
            matches!(next.frame, OutboundFrame::Event { .. }),
            "first consumer closed shared provider"
        );
        next.complete();
        let provider = second.snapshot().provider;
        drop(second);
        let close = connection.writes.recv().await.unwrap();
        assert_eq!(
            close.frame,
            OutboundFrame::Close {
                subscription_id: format!("fava-{}", provider.get())
            }
        );
        close.complete();
        assert!(fixture.connects.try_recv().is_err());
        drop(witness);
        drop(keep);
        connection.closed.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn offline_deadline_seals_coverage_and_due_req_sends_on_readiness() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let alice = profile(Keys::generate().public_key());
        let bob = profile(Keys::generate().public_key());
        let start = Instant::now();
        let first = relays.read(relay(), [alice.clone()]);
        let connect = fixture.connects.recv().await.unwrap();
        assert_eq!(Instant::now() - start, Duration::ZERO);
        tokio::time::advance(Duration::from_millis(25)).await;
        let second = relays.read(relay(), [bob.clone()]);
        let covering = relays.read(relay(), [alice.clone()]);
        assert_ne!(first.snapshot().provider, second.snapshot().provider);
        assert_eq!(first.snapshot().provider, covering.snapshot().provider);
        tokio::time::advance(Duration::from_millis(5)).await;
        let mut connection = connect.succeed();
        let req = connection.writes.recv().await.unwrap();
        assert_eq!(Instant::now() - start, Duration::from_millis(30));
        assert!(matches!(&req.frame, OutboundFrame::Req { filters, .. } if filters == &[alice]));
        req.complete();
        let req = connection.writes.recv().await.unwrap();
        assert_eq!(Instant::now() - start, Duration::from_millis(45));
        assert!(matches!(&req.frame, OutboundFrame::Req { filters, .. } if filters == &[bob]));
        req.complete();
        assert!(fixture.connects.try_recv().is_err());
        drop(first);
        drop(second);
        drop(covering);
        connection.closed.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn late_covered_claim_keeps_provider_eose_and_uncovered_claim_never_rewrites_it() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let alice = Keys::generate().public_key();
        let carol = Keys::generate().public_key();
        let broad = Filter::new().kind(Kind::Metadata).authors([alice, carol]);
        let first = relays.read(relay(), [broad.clone()]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        connection.writes.recv().await.unwrap().complete();
        receiving(&first).await;
        let provider = first.snapshot().provider;
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: format!("fava-{}", provider.get()),
            }))
            .await
            .unwrap();
        let mut changes = first.live().changes();
        while first.snapshot().processed_initial_response.is_none() {
            changes.changed().await.unwrap();
        }
        let history = first.snapshot().processed_initial_response.clone();
        tokio::time::advance(Duration::from_secs(5)).await;
        let late = relays.read(relay(), [profile(alice)]);
        assert_eq!(late.snapshot().processed_initial_response, history);
        assert_eq!(late.snapshot().provider, provider);
        assert_eq!(
            &*late.snapshot().provider_filters,
            std::slice::from_ref(&broad)
        );
        assert_eq!(&*late.snapshot().filters, &[profile(alice)]);
        let bob = profile(Keys::generate().public_key());
        let second = relays.read(relay(), [bob.clone()]);
        let req = connection.writes.recv().await.unwrap();
        assert!(matches!(&req.frame, OutboundFrame::Req { filters, .. } if filters == &[bob]));
        req.complete();
        receiving(&second).await;
        assert_eq!(&*first.snapshot().provider_filters, &[broad]);
        assert_eq!(first.snapshot().processed_initial_response, history);
        assert!(
            connection.writes.try_recv().is_err(),
            "late attachment emitted wire work"
        );
        drop(first);
        assert_eq!(late.snapshot().provider, provider);
        drop(late);
        let close = connection.writes.recv().await.unwrap();
        assert_eq!(
            close.frame,
            OutboundFrame::Close {
                subscription_id: format!("fava-{}", provider.get())
            }
        );
        close.complete();
        drop(second);
        connection.closed.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn pending_release_removes_only_its_filter_and_does_not_extend_deadline() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let first = relays.read(relay(), [profile(Keys::generate().public_key())]);
        let connect = fixture.connects.recv().await.unwrap();
        let start = Instant::now();
        tokio::time::advance(Duration::from_millis(5)).await;
        let bob = profile(Keys::generate().public_key());
        let second = relays.read(relay(), [bob.clone()]);
        drop(first);
        let mut connection = connect.succeed();
        let req = connection.writes.recv().await.unwrap();
        assert_eq!(Instant::now() - start, GROUP_WINDOW);
        assert!(matches!(&req.frame, OutboundFrame::Req { filters, .. } if filters == &[bob]));
        req.complete();
        drop(second);
        connection.closed.await.unwrap();
    }

    #[test]
    fn native_constraints_and_limits_are_preserved_without_cross_products() {
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let baseline = profile(alice).since(Timestamp::from_secs(5));
        let different = profile(bob).since(Timestamp::from_secs(6));
        assert!(merge(std::slice::from_ref(&baseline), &[different]).is_none());
        assert!(merge(&[profile(alice).limit(1)], &[profile(bob).limit(1)]).is_none());
        assert!(covers(
            &[profile(alice).limit(1)],
            &[profile(alice).limit(1)]
        ));
        assert!(!covers(
            &[Filter::new()
                .kind(Kind::Metadata)
                .authors([alice, bob])
                .limit(1)],
            &[profile(alice).limit(1)]
        ));
        assert!(
            merge(
                &[profile(alice)],
                &[Filter::new().kind(Kind::TextNote).author(bob)]
            )
            .is_none()
        );
        assert!(
            merge(
                std::slice::from_ref(&baseline),
                &[profile(bob).since(Timestamp::from_secs(5))]
            )
            .is_some()
        );
        assert!(!covers(&[baseline], &[]));
    }

    #[tokio::test(start_paused = true)]
    async fn final_group_release_orders_close_after_held_req_without_disturbing_send() {
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let first = relays.read(relay(), [profile(Keys::generate().public_key())]);
        let second = relays.read(relay(), [profile(Keys::generate().public_key())]);
        let mut connection = fixture.connects.recv().await.unwrap().succeed();
        let keep = relays.send(relay(), event());
        let send = connection.writes.recv().await.unwrap();
        assert!(matches!(send.frame, OutboundFrame::Event { .. }));
        send.complete();
        let held = connection.writes.recv().await.unwrap();
        assert!(matches!(held.frame, OutboundFrame::Req { .. }));
        let provider = first.snapshot().provider;
        drop(first);
        drop(second);
        let witness = relays.send(relay(), event());
        let next = connection.writes.recv().await.unwrap();
        assert!(
            matches!(next.frame, OutboundFrame::Event { .. }),
            "CLOSE overtook a held REQ"
        );
        next.complete();
        held.complete();
        let close = connection.writes.recv().await.unwrap();
        assert_eq!(
            close.frame,
            OutboundFrame::Close {
                subscription_id: format!("fava-{}", provider.get())
            }
        );
        close.complete();
        assert!(fixture.connects.try_recv().is_err());
        drop(witness);
        drop(keep);
        connection.closed.await.unwrap();
        relays.shutdown().await;
    }
}
