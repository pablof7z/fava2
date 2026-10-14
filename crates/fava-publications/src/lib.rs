//! Durable publication intents and their retained event records.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_accounts::Accounts;
use fava_event_model::{Event, EventRecord};
pub use fava_relay::RecordSink;
use fava_relay::{Relay, Send as RelaySend, SendReply, Sent};
use fava_routing::{RouteRequest, Routing};
use fava_scope::ResolvedScope;
use nostr::prelude::{PublicKey, RelayUrl, Timestamp};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// Stable identity allocated for one publication intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PublicationId(u128);

impl PublicationId {
    pub fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        Self(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before unix epoch")
                .as_nanos()
                << 32
                | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32),
        )
    }
}

impl fmt::Display for PublicationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// A relay's first answer for one publication intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayAnswer {
    Accepted { message: String, at: Timestamp },
    Refused { message: String },
}

/// All durable facts of one independently resumable publication intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationRecord {
    pub id: PublicationId,
    pub record: EventRecord,
    pub scope: ResolvedScope,
    pub targets: BTreeSet<RelayUrl>,
    pub answers: BTreeMap<RelayUrl, RelayAnswer>,
    pub routing_finished: bool,
    pub stopped: bool,
}

impl PublicationRecord {
    pub fn unanswered_relays(&self) -> impl Iterator<Item = &RelayUrl> {
        self.targets
            .iter()
            .filter(|relay| !self.answers.contains_key(*relay))
    }
}

/// Physical persistence failure from the selected publication store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// Per-intent persistence. The adapter owns its format and retention.
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}

/// The assembled producers that advance saved publication intents.
#[derive(Clone)]
struct Delivery {
    accounts: Accounts,
    routing: Routing,
    relay: Arc<dyn Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>,
}

enum SendResult {
    Answer(Sent),
    GaveUp(SendReply),
}

impl Delivery {
    fn new(
        accounts: Accounts,
        routing: Routing,
        relay: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static,
    ) -> Self {
        Self {
            accounts,
            routing,
            relay: Arc::new(relay),
        }
    }
}

/// A publication could not be admitted.
#[derive(Debug)]
pub enum PublishError {
    Closed,
    NoDeliveryPath,
    Store(StoreFailure),
}

impl fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => formatter.write_str("publications are shut down"),
            Self::NoDeliveryPath => formatter.write_str("publication has no delivery path"),
            Self::Store(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PublishError {}

/// Owns independent durable publication intents and supplies their retained records.
#[derive(Clone)]
pub struct Publications {
    store: Arc<dyn PublicationStore>,
    records: Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>,
    emitted: RecordSink,
    delivery: Option<Delivery>,
    running: Arc<Mutex<BTreeMap<PublicationId, CancellationToken>>>,
    admission: Arc<Mutex<()>>,
    closed: Arc<AtomicBool>,
    tasks: TaskTracker,
}

impl Publications {
    pub fn open(store: impl PublicationStore, emitted: RecordSink) -> Result<Self, StoreFailure> {
        let store = Arc::new(store);
        let records = store
            .load()?
            .into_iter()
            .map(|record| (record.id, record))
            .collect();
        Ok(Self {
            store,
            records: Arc::new(Mutex::new(records)),
            emitted,
            delivery: None,
            running: Arc::new(Mutex::new(BTreeMap::new())),
            admission: Arc::new(Mutex::new(())),
            closed: Arc::new(AtomicBool::new(false)),
            tasks: TaskTracker::new(),
        })
    }

    /// Opens stored intents and resumes their signing, routing, and sends.
    pub fn open_with_delivery(
        store: impl PublicationStore,
        accounts: Accounts,
        routing: Routing,
        relay: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static,
        emitted: RecordSink,
    ) -> Result<Self, StoreFailure> {
        let store = Arc::new(store);
        let records: BTreeMap<_, _> = store
            .load()?
            .into_iter()
            .map(|record| (record.id, record))
            .collect();
        let publications = Self {
            store,
            records: Arc::new(Mutex::new(records)),
            emitted,
            delivery: Some(Delivery::new(accounts, routing, relay)),
            running: Arc::new(Mutex::new(BTreeMap::new())),
            admission: Arc::new(Mutex::new(())),
            closed: Arc::new(AtomicBool::new(false)),
            tasks: TaskTracker::new(),
        };
        let restored = publications
            .records
            .lock()
            .expect("publication records lock poisoned")
            .values()
            .cloned()
            .collect::<Vec<_>>();
        for publication in &restored {
            (publications.emitted)(publication.record.clone());
        }
        for publication in restored {
            let id = publication.id;
            publications.resume(id);
        }
        Ok(publications)
    }

    /// Retains one full record and the resolved scope that directed it.
    pub fn publish(
        &self,
        record: EventRecord,
        scope: ResolvedScope,
    ) -> Result<PublicationId, PublishError> {
        let _admission = self
            .admission
            .lock()
            .expect("publications admission lock poisoned");
        if self.closed.load(Ordering::Acquire) {
            return Err(PublishError::Closed);
        }
        if !scope.relays() || (scope.work_relays().is_empty() && !scope.uses_routers()) {
            return Err(PublishError::NoDeliveryPath);
        }
        let mut relays = record.relays().clone();
        let targets = scope.work_relays().clone();
        let routing_finished = !scope.uses_routers();
        for relay in &targets {
            relays.entry(relay.clone()).or_insert(None);
        }
        let publication = PublicationRecord {
            id: PublicationId::new(),
            record: EventRecord::new(Arc::clone(record.event()), relays),
            scope,
            targets,
            answers: BTreeMap::new(),
            routing_finished,
            stopped: false,
        };
        self.store.save(&publication).map_err(PublishError::Store)?;
        let id = publication.id;
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .insert(id, publication.clone());
        (self.emitted)(publication.record.clone());
        self.resume_admitted(id);
        Ok(id)
    }

    pub fn publication(&self, id: PublicationId) -> Option<PublicationRecord> {
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .get(&id)
            .cloned()
    }

    pub fn answer(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        answer: RelayAnswer,
    ) -> Result<(), StoreFailure> {
        self.change(id, |publication| {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                publication.answers.entry(relay.clone())
            {
                if let RelayAnswer::Accepted { at, .. } = &answer {
                    let mut relays = publication.record.relays().clone();
                    relays.insert(relay.clone(), Some(*at));
                    publication.record =
                        EventRecord::new(Arc::clone(publication.record.event()), relays);
                }
                entry.insert(answer);
            }
        })
    }

    pub fn stop(&self, id: PublicationId) -> Result<(), StoreFailure> {
        self.change(id, |publication| publication.stopped = true)?;
        if let Some(cancellation) = self
            .running
            .lock()
            .expect("publication runners lock poisoned")
            .get(&id)
        {
            cancellation.cancel();
        }
        Ok(())
    }

    /// Stops transient delivery work without changing durable publication intent.
    pub fn shutdown(&self) -> impl std::future::Future<Output = ()> + Send + 'static + use<> {
        let _admission = self
            .admission
            .lock()
            .expect("publications admission lock poisoned");
        self.closed.store(true, Ordering::Release);
        let cancellations = self
            .running
            .lock()
            .expect("publication runners lock poisoned")
            .values()
            .cloned()
            .collect::<Vec<_>>();
        for cancellation in cancellations {
            cancellation.cancel();
        }
        self.tasks.close();
        let tasks = self.tasks.clone();
        async move { tasks.wait().await }
    }

    fn change(
        &self,
        id: PublicationId,
        change: impl FnOnce(&mut PublicationRecord),
    ) -> Result<(), StoreFailure> {
        let mut records = self
            .records
            .lock()
            .expect("publication records lock poisoned");
        let Some(publication) = records.get(&id).cloned() else {
            return Ok(());
        };
        let mut publication = publication;
        change(&mut publication);
        let record = publication.record.clone();
        records.insert(id, publication.clone());
        let _ = self.store.save(&publication);
        drop(records);
        (self.emitted)(record);
        Ok(())
    }

    fn resume(&self, id: PublicationId) {
        let _admission = self
            .admission
            .lock()
            .expect("publications admission lock poisoned");
        self.resume_admitted(id);
    }

    fn resume_admitted(&self, id: PublicationId) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let Some(delivery) = self.delivery.clone() else {
            return;
        };
        let cancellation = CancellationToken::new();
        let mut running = self
            .running
            .lock()
            .expect("publication runners lock poisoned");
        if running.contains_key(&id) {
            return;
        }
        running.insert(id, cancellation.clone());
        drop(running);
        let publications = self.clone();
        let ticket = self.tasks.token();
        tokio::spawn(async move {
            let _ticket = ticket;
            publications.deliver(id, delivery, cancellation).await;
            publications
                .running
                .lock()
                .expect("publication runners lock poisoned")
                .remove(&id);
        });
    }

    async fn deliver(
        &self,
        id: PublicationId,
        delivery: Delivery,
        cancellation: CancellationToken,
    ) {
        let Some(record) = self.publication(id) else {
            return;
        };
        if record.stopped {
            return;
        }
        let mut route = (!record.routing_finished && record.scope.uses_routers()).then(|| {
            delivery
                .routing
                .route(RouteRequest::publication((**record.record.event()).clone()))
        });
        let mut route_progress = route.as_ref().map(|route| route.live());
        if let Some(current) = &route {
            match self.apply_route(id, current) {
                Ok(true) => {
                    route = None;
                    route_progress = None;
                }
                Ok(false) => {}
                Err(_) => return,
            }
        }
        let signing = self.signed_event(id, &delivery, &record);
        tokio::pin!(signing);
        let mut event = None;
        let mut sends = tokio::task::JoinSet::new();
        let mut replies = tokio::task::JoinSet::new();
        let mut started = BTreeSet::new();
        let accepted = tokio::sync::watch::channel(
            record
                .answers
                .values()
                .any(|answer| matches!(answer, RelayAnswer::Accepted { .. })),
        )
        .0;
        loop {
            if let Some(event) = &event {
                self.start_sends(id, &delivery, event, &mut started, &mut sends, &accepted);
            }
            if route.is_none() && event.is_some() && sends.is_empty() && replies.is_empty() {
                return;
            }
            tokio::select! {
                _ = cancellation.cancelled() => {
                    sends.abort_all();
                    replies.abort_all();
                    return;
                }
                signed = &mut signing, if event.is_none() => {
                    let Some(signed) = signed else { return; };
                    event = Some(signed);
                }
                changed = async {
                    match &mut route_progress {
                        Some(progress) => progress.changed().await.is_ok(),
                        None => std::future::pending().await,
                    }
                }, if route.is_some() => {
                    if !changed {
                        return;
                    }
                    if let Some(current) = &route {
                        match self.apply_route(id, current) {
                            Ok(true) => {
                                route = None;
                                route_progress = None;
                            }
                            Ok(false) => {},
                            Err(_) => return,
                        }
                    }
                }
                answer = sends.join_next(), if !sends.is_empty() => {
                    if let Some(Ok(Some((relay, result)))) = answer {
                        match result {
                            SendResult::Answer(Sent::Accepted { message }) => {
                                if self
                                    .record_relay_answer(
                                        id,
                                        relay,
                                        Sent::Accepted { message },
                                        &accepted,
                                    )
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            SendResult::Answer(Sent::Refused { message }) => {
                                if self
                                    .record_relay_answer(
                                        id,
                                        relay,
                                        Sent::Refused { message },
                                        &accepted,
                                    )
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            SendResult::GaveUp(reply) => {
                                replies.spawn(async move { (relay, reply.await) });
                            }
                        }
                    }
                }
                answer = replies.join_next(), if !replies.is_empty() => {
                    if let Some(Ok((relay, Some(answer)))) = answer {
                        if self
                            .record_relay_answer(id, relay, answer, &accepted)
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
        }
    }

    fn record_relay_answer(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        answer: Sent,
        accepted: &tokio::sync::watch::Sender<bool>,
    ) -> Result<(), StoreFailure> {
        match answer {
            Sent::Accepted { message } => {
                self.answer(
                    id,
                    relay,
                    RelayAnswer::Accepted {
                        message,
                        at: Timestamp::now(),
                    },
                )?;
                accepted.send_replace(true);
            }
            Sent::Refused { message } => {
                self.answer(id, relay, RelayAnswer::Refused { message })?;
            }
        }
        Ok(())
    }

    async fn signed_event(
        &self,
        id: PublicationId,
        delivery: &Delivery,
        record: &PublicationRecord,
    ) -> Option<nostr::prelude::Event> {
        if let Some(event) = record.record.event().signed() {
            return Some(event);
        }
        let body = record.record.event();
        let builder = nostr::prelude::EventBuilder::new(body.kind, body.content.clone())
            .tags(body.tags.clone())
            .custom_created_at(body.created_at);
        let author = record.scope.account().unwrap_or(body.pubkey);
        let mut signing = delivery.accounts.wait_and_sign(builder, author).live();
        loop {
            if let Some(result) = signing.snapshot().as_ref() {
                let signed = result.as_ref().ok()?.clone();
                let event: Event = signed.clone().into();
                self.change(id, |publication| {
                    publication.record =
                        EventRecord::new(Arc::new(event), publication.record.relays().clone());
                })
                .ok()?;
                return Some(signed);
            }
            signing.changed().await.ok()?;
        }
    }

    fn add_targets(
        &self,
        id: PublicationId,
        targets: impl IntoIterator<Item = RelayUrl>,
    ) -> Result<(), StoreFailure> {
        self.change(id, |publication| {
            let mut relays = publication.record.relays().clone();
            for relay in targets {
                publication.targets.insert(relay.clone());
                relays.entry(relay).or_insert(None);
            }
            publication.record = EventRecord::new(Arc::clone(publication.record.event()), relays);
        })
    }

    fn apply_route(
        &self,
        id: PublicationId,
        route: &fava_routing::Route,
    ) -> Result<bool, StoreFailure> {
        let snapshot = route.snapshot();
        self.add_targets(
            id,
            snapshot
                .destinations()
                .iter()
                .map(|destination| destination.relay().clone()),
        )?;
        if snapshot.finished() {
            self.change(id, |publication| publication.routing_finished = true)?;
        }
        Ok(snapshot.finished())
    }

    fn start_sends(
        &self,
        id: PublicationId,
        delivery: &Delivery,
        event: &nostr::prelude::Event,
        started: &mut BTreeSet<RelayUrl>,
        sends: &mut tokio::task::JoinSet<Option<(RelayUrl, SendResult)>>,
        accepted: &tokio::sync::watch::Sender<bool>,
    ) {
        let Some(record) = self.publication(id) else {
            return;
        };
        if record.stopped {
            return;
        }
        for relay in record.unanswered_relays().cloned() {
            if started.insert(relay.clone()) {
                let send =
                    (delivery.relay)(relay.clone(), record.scope.account()).send(event.clone());
                let accepted_elsewhere = accepted.subscribe();
                sends.spawn(async move {
                    wait_for_send(send, accepted_elsewhere)
                        .await
                        .map(|result| (relay, result))
                });
            }
        }
    }
}

async fn wait_for_send(
    mut send: RelaySend,
    mut accepted_elsewhere: tokio::sync::watch::Receiver<bool>,
) -> Option<SendResult> {
    let mut progress = send.progress();
    loop {
        let attempts = progress.snapshot().attempts;
        if attempts >= 20 && *accepted_elsewhere.borrow() {
            return Some(SendResult::GaveUp(send.release()));
        }
        tokio::select! {
            answer = &mut send => return answer.map(SendResult::Answer),
            _ = progress.changed() => {},
            changed = accepted_elsewhere.changed() => {
                if changed.is_err() {
                    return send.await.map(SendResult::Answer);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sink(records: mpsc::UnboundedSender<EventRecord>) -> RecordSink {
        Arc::new(move |record| {
            let _ = records.send(record);
        })
    }

    fn discarded() -> RecordSink {
        Arc::new(|_| {})
    }
    use fava_event_model::Event;
    use fava_live::{Changes, Value};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_routing::{Destination, Router, RouterObservation, RouterWork, Routers};
    use fava_scope::{Scope, Sources, Update};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};
    use std::collections::BTreeSet;
    use std::sync::Condvar;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc as std_mpsc;
    use std::time::Duration;
    use tokio::sync::{mpsc, oneshot};

    #[derive(Clone, Default)]
    struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

    impl PublicationStore for MemoryStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct FailingUpdatesStore(Arc<AtomicUsize>);

    impl PublicationStore for FailingUpdatesStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }

        fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(())
            } else {
                Err(StoreFailure::new("disk unavailable"))
            }
        }
    }

    #[derive(Clone)]
    struct BlockingUpdateStore {
        records: Arc<Mutex<Vec<PublicationRecord>>>,
        saves: Arc<AtomicUsize>,
        first_update_started: Arc<(Mutex<bool>, Condvar)>,
        release_first_update: Arc<(Mutex<bool>, Condvar)>,
        second_update_started: Arc<Mutex<Option<std_mpsc::Sender<()>>>>,
    }

    #[derive(Clone)]
    struct BlockingAdmissionStore {
        records: Arc<Mutex<Vec<PublicationRecord>>>,
        started: Arc<Mutex<Option<std_mpsc::Sender<()>>>>,
        release: Arc<Mutex<std_mpsc::Receiver<()>>>,
    }

    impl PublicationStore for BlockingAdmissionStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.records.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            if let Some(started) = self.started.lock().unwrap().take() {
                started.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            }
            let mut records = self.records.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    impl BlockingUpdateStore {
        fn new(second_update_started: std_mpsc::Sender<()>) -> Self {
            Self {
                records: Arc::default(),
                saves: Arc::new(AtomicUsize::new(0)),
                first_update_started: Arc::new((Mutex::new(false), Condvar::new())),
                release_first_update: Arc::new((Mutex::new(false), Condvar::new())),
                second_update_started: Arc::new(Mutex::new(Some(second_update_started))),
            }
        }

        fn wait_for_first_update(&self) {
            let (started, wake) = &*self.first_update_started;
            let mut started = started.lock().unwrap();
            while !*started {
                started = wake.wait(started).unwrap();
            }
        }

        fn release_first_update(&self) {
            let (released, wake) = &*self.release_first_update;
            *released.lock().unwrap() = true;
            wake.notify_all();
        }
    }

    impl PublicationStore for BlockingUpdateStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.records.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            match self.saves.fetch_add(1, Ordering::SeqCst) {
                1 => {
                    let (started, wake) = &*self.first_update_started;
                    *started.lock().unwrap() = true;
                    wake.notify_all();
                    let (released, wake) = &*self.release_first_update;
                    let mut released = released.lock().unwrap();
                    while !*released {
                        released = wake.wait(released).unwrap();
                    }
                }
                2 => {
                    if let Some(started) = self.second_update_started.lock().unwrap().take() {
                        let _ = started.send(());
                    }
                }
                _ => {}
            }
            let mut records = self.records.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    #[derive(Clone)]
    struct TestTransport(mpsc::UnboundedSender<oneshot::Sender<TransportSession>>);

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.0.clone();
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
            Box::pin(async { Err(TransportError::new("test transport has no document")) })
        }
    }

    struct StaticRelay(RelayUrl);

    impl Router for StaticRelay {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            Box::new(StaticRelayWork(self.0.clone()))
        }
    }

    struct StaticRelayWork(RelayUrl);

    impl RouterWork for StaticRelayWork {
        fn routes(&self, _: &[Destination]) -> RouterObservation {
            RouterObservation {
                destinations: vec![Destination {
                    relay: self.0.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                }],
                finished: true,
            }
        }
    }

    struct CountingRouter(Arc<AtomicUsize>);

    impl Router for CountingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::new(StaticRelayWork(
                RelayUrl::parse("wss://unexpected.example").unwrap(),
            ))
        }
    }

    #[derive(Clone)]
    struct RacingRouter {
        observation: Value<RouterObservation>,
        passes: Arc<(Mutex<usize>, Condvar)>,
    }

    impl Router for RacingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            Box::new(RacingWork {
                observation: self.observation.clone(),
                passes: Arc::clone(&self.passes),
            })
        }
    }

    struct RacingWork {
        observation: Value<RouterObservation>,
        passes: Arc<(Mutex<usize>, Condvar)>,
    }

    impl RouterWork for RacingWork {
        fn routes(&self, _: &[Destination]) -> RouterObservation {
            let observation = self.observation.snapshot().as_ref().clone();
            let (passes, wake) = &*self.passes;
            *passes.lock().unwrap() += 1;
            wake.notify_all();
            observation
        }

        fn changes(&self) -> Option<Changes> {
            Some(self.observation.live().changes())
        }
    }

    #[derive(Clone)]
    struct RacingStore {
        records: Arc<Mutex<Vec<PublicationRecord>>>,
        saves: Arc<AtomicUsize>,
        triggered: Arc<AtomicBool>,
        final_observation: Value<RouterObservation>,
        final_state: RouterObservation,
        passes: Arc<(Mutex<usize>, Condvar)>,
    }

    impl PublicationStore for RacingStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.records.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.records.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            drop(records);
            if self.saves.fetch_add(1, Ordering::SeqCst) == 1
                && !self.triggered.swap(true, Ordering::SeqCst)
            {
                self.final_observation
                    .set(self.final_state.clone())
                    .unwrap();
                let (passes, wake) = &*self.passes;
                tokio::task::block_in_place(|| {
                    let mut passes = passes.lock().unwrap();
                    while *passes < 2 {
                        passes = wake.wait(passes).unwrap();
                    }
                });
            }
            Ok(())
        }
    }

    #[test]
    fn emits_full_records_after_retained_creation_and_answer_changes() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "emit")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let (emitted, mut records) = mpsc::unbounded_channel();
        let publications = Publications::open(MemoryStore::default(), sink(emitted)).unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([relay.clone()])),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();
        assert_eq!(
            records.try_recv().unwrap().relays().get(&relay),
            Some(&None)
        );

        let accepted_at = Timestamp::from_secs(7);
        publications
            .answer(
                id,
                relay.clone(),
                RelayAnswer::Accepted {
                    message: "stored".into(),
                    at: accepted_at,
                },
            )
            .unwrap();
        assert_eq!(
            records.try_recv().unwrap().relays().get(&relay),
            Some(&Some(accepted_at))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn shutdown_waits_for_publish_admission_and_preserves_its_durable_intent() {
        let (started, admitted) = std_mpsc::channel();
        let (release, blocked) = std_mpsc::channel();
        let store = BlockingAdmissionStore {
            records: Arc::default(),
            started: Arc::new(Mutex::new(Some(started))),
            release: Arc::new(Mutex::new(blocked)),
        };
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let (connects, _requests) = mpsc::unbounded_channel();
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::new(
            relay_url.clone(),
            Arc::new(TestTransport(connects)),
            sink(records),
        );
        let delivery_relay = relay.clone();
        let publications = Publications::open_with_delivery(
            store.clone(),
            Accounts::new(),
            Routing::new(),
            move |_, _| delivery_relay.clone(),
            discarded(),
        )
        .unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "admitted")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay_url])),
                ..Default::default()
            },
            ..Default::default()
        });
        let publishing_owner = publications.clone();
        let publishing = tokio::spawn(async move {
            publishing_owner.publish(EventRecord::new(Arc::new(event), BTreeMap::new()), scope)
        });
        admitted
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();

        let stopping_owner = publications.clone();
        let mut stopping = tokio::spawn(async move { stopping_owner.shutdown().await });
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), &mut stopping)
                .await
                .is_err()
        );
        release.send(()).unwrap();
        let id = publishing.await.unwrap().unwrap();
        stopping.await.unwrap();

        let saved = store.records.lock().unwrap().clone();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, id);
        assert!(!saved[0].stopped);
        let later: Event = EventBuilder::new(Kind::TextNote, "late")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        assert!(matches!(
            publications.publish(
                EventRecord::new(Arc::new(later), BTreeMap::new()),
                ResolvedScope::default(),
            ),
            Err(PublishError::Closed)
        ));
        relay.shutdown().await;
    }

    #[test]
    fn retains_a_full_record_scope_and_intended_relay() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "hello")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let publications = Publications::open(MemoryStore::default(), discarded()).unwrap();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        });

        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();

        let publication = publications.publication(id).unwrap();
        assert_eq!(publication.scope, scope);
        assert_eq!(publication.record.relays().get(&relay), Some(&None));
    }

    #[test]
    fn later_persistence_failure_does_not_stop_publication_progress() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "progress")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let publications = Publications::open(FailingUpdatesStore::default(), discarded()).unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([relay.clone()])),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();

        publications
            .answer(
                id,
                relay.clone(),
                RelayAnswer::Refused {
                    message: "blocked".into(),
                },
            )
            .unwrap();

        assert!(matches!(
            publications.publication(id).unwrap().answers.get(&relay),
            Some(RelayAnswer::Refused { message }) if message == "blocked"
        ));
    }

    #[test]
    fn serializes_updates_before_saving_the_durable_record() {
        let first_relay = RelayUrl::parse("wss://first.example").unwrap();
        let second_relay = RelayUrl::parse("wss://second.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "save order")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let (second_update_started, second_update_seen) = std_mpsc::channel();
        let store = BlockingUpdateStore::new(second_update_started);
        let publications = Publications::open(store.clone(), discarded()).unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([
                            first_relay.clone(),
                            second_relay.clone(),
                        ])),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();

        let first_publications = publications.clone();
        let first = std::thread::spawn(move || {
            first_publications.answer(
                id,
                first_relay,
                RelayAnswer::Refused {
                    message: "first".into(),
                },
            )
        });
        store.wait_for_first_update();

        let (second_call_started, second_call_seen) = std_mpsc::channel();
        let second_publications = publications.clone();
        let second = std::thread::spawn(move || {
            second_call_started.send(()).unwrap();
            second_publications.answer(
                id,
                second_relay,
                RelayAnswer::Refused {
                    message: "second".into(),
                },
            )
        });
        second_call_seen.recv().unwrap();
        let overlapping_save = second_update_seen.recv_timeout(Duration::from_millis(100));
        store.release_first_update();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();

        assert!(overlapping_save.is_err());
        let saved = store.load().unwrap();
        assert_eq!(saved.len(), 1);
        assert!(
            saved[0]
                .answers
                .contains_key(&RelayUrl::parse("wss://first.example").unwrap())
        );
        assert!(
            saved[0]
                .answers
                .contains_key(&RelayUrl::parse("wss://second.example").unwrap())
        );
    }

    #[tokio::test]
    async fn reopens_signs_and_sends_a_saved_intent() {
        let keys = Keys::generate();
        let account = keys.public_key();
        let signed = EventBuilder::new(Kind::TextNote, "saved")
            .finalize(&keys)
            .unwrap();
        let unsigned = Event {
            sig: None,
            ..signed.clone().into()
        };
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = ResolvedScope::from(Scope {
            account: Update::set(Some(account)),
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
                ..Default::default()
            },
        });
        let store = MemoryStore::default();
        let saved = Publications::open(store.clone(), discarded()).unwrap();
        let id = saved
            .publish(EventRecord::new(Arc::new(unsigned), BTreeMap::new()), scope)
            .unwrap();
        drop(saved);

        let accounts = Accounts::new();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys)))
            .unwrap();
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport: Arc<dyn Transport> = Arc::new(TestTransport(connects));
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::new(relay_url.clone(), transport, sink(records));
        let acquired_as = Arc::new(Mutex::new(Vec::new()));
        let seen_accounts = Arc::clone(&acquired_as);
        let publications = Publications::open_with_delivery(
            store,
            accounts,
            Routing::new(),
            move |_, account| {
                seen_accounts.lock().unwrap().push(account);
                relay.clone()
            },
            discarded(),
        )
        .unwrap();

        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            request
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                    completion: Box::pin(async {}),
                })
                .is_ok()
        );
        let event = match written.recv().await.unwrap() {
            OutboundFrame::Event(event) => event,
            _ => panic!("publication wrote a non-event"),
        };
        assert_eq!(event.id, signed.id);
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = publications.publication(id).unwrap();
                if publication.answers.contains_key(&relay_url) {
                    return publication;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(publication.record.event().sig.is_some());
        assert!(matches!(
            publication.answers.get(&relay_url),
            Some(RelayAnswer::Accepted { message, .. }) if message == "stored"
        ));
        assert_eq!(*acquired_as.lock().unwrap(), vec![Some(account)]);
    }

    #[tokio::test]
    async fn routing_finishes_and_persists_before_an_unsigned_event_can_sign() {
        let keys = Keys::generate();
        let signed = EventBuilder::new(Kind::TextNote, "route first")
            .finalize(&keys)
            .unwrap();
        let unsigned = Event {
            sig: None,
            ..signed.into()
        };
        let relay = RelayUrl::parse("wss://route.example").unwrap();
        let routing = Routing::new();
        let (connects, _) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport(connects));
        let (records, _) = mpsc::unbounded_channel();
        let runtime = Relay::new(relay.clone(), transport, sink(records));
        let first_runtime = runtime.clone();
        let publications = Publications::open_with_delivery(
            MemoryStore::default(),
            Accounts::new(),
            routing.clone(),
            move |_, _| first_runtime.clone(),
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(unsigned), BTreeMap::new()),
                ResolvedScope::default(),
            )
            .unwrap();

        routing.install(Routers::new().with(StaticRelay(relay.clone())));
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = publications.publication(id).unwrap();
                if publication.routing_finished {
                    return publication;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(publication.targets.contains(&relay));
        assert!(publication.record.event().sig.is_none());

        let reopened_store = MemoryStore(Arc::new(Mutex::new(vec![publication])));
        let opens = Arc::new(AtomicUsize::new(0));
        let reopened_routing = Routing::new();
        reopened_routing.install(Routers::new().with(CountingRouter(Arc::clone(&opens))));
        let _reopened = Publications::open_with_delivery(
            reopened_store,
            Accounts::new(),
            reopened_routing,
            move |_, _| runtime.clone(),
            discarded(),
        )
        .unwrap();
        tokio::task::yield_now().await;
        assert_eq!(opens.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn route_update_during_initial_application_survives_signing_and_answering() {
        let keys = Keys::generate();
        let signed = EventBuilder::new(Kind::TextNote, "route race")
            .finalize(&keys)
            .unwrap();
        let unsigned = Event {
            sig: None,
            ..signed.into()
        };
        let direct = RelayUrl::parse("wss://direct.example").unwrap();
        let first = RelayUrl::parse("wss://first.example").unwrap();
        let final_relay = RelayUrl::parse("wss://final.example").unwrap();
        let destination = |relay: RelayUrl| Destination {
            relay,
            filters: Vec::new(),
            covers: BTreeSet::new(),
        };
        let initial = RouterObservation {
            destinations: vec![destination(first)],
            finished: false,
        };
        let final_state = RouterObservation {
            destinations: vec![destination(final_relay.clone())],
            finished: true,
        };
        let observation = Value::new(initial);
        let passes = Arc::new((Mutex::new(0), Condvar::new()));
        let routing = Routing::new();
        routing.install(Routers::new().with(RacingRouter {
            observation: observation.clone(),
            passes: Arc::clone(&passes),
        }));
        let store = RacingStore {
            records: Arc::default(),
            saves: Arc::new(AtomicUsize::new(0)),
            triggered: Arc::new(AtomicBool::new(false)),
            final_observation: observation,
            final_state,
            passes,
        };
        let author = keys.public_key();
        let accounts = Accounts::new();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys)))
            .unwrap();
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport(connects));
        let (records, _) = mpsc::unbounded_channel();
        let runtime = Relay::new(direct.clone(), transport, sink(records));
        let publications = Publications::open_with_delivery(
            store,
            accounts,
            routing,
            move |_, _| runtime.clone(),
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(unsigned), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    account: Update::set(Some(author)),
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([direct.clone()])),
                        ..Default::default()
                    },
                }),
            )
            .unwrap();

        let connect = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            connect
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                    completion: Box::pin(async {}),
                })
                .is_ok()
        );
        let event = match written.recv().await.unwrap() {
            OutboundFrame::Event(event) => event,
            frame => panic!("expected EVENT, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = publications.publication(id).unwrap();
                if publication.routing_finished
                    && publication.targets.contains(&final_relay)
                    && publication.answers.contains_key(&direct)
                    && publication.record.event().sig.is_some()
                {
                    return publication;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(publication.targets.contains(&direct));
        assert!(matches!(
            publication.answers.get(&direct),
            Some(RelayAnswer::Accepted { .. })
        ));
    }

    #[tokio::test]
    async fn offline_send_does_not_block_a_route_added_later() {
        let keys = Keys::generate();
        let event: Event = EventBuilder::new(Kind::TextNote, "two relays")
            .finalize(&keys)
            .unwrap()
            .into();
        let offline = RelayUrl::parse("wss://offline.example").unwrap();
        let later = RelayUrl::parse("wss://later.example").unwrap();
        let routing = Routing::new();
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport: Arc<dyn Transport> = Arc::new(TestTransport(connects));
        let relays = Arc::new(Mutex::new(BTreeMap::new()));
        let relays_for_delivery = Arc::clone(&relays);
        let publications = Publications::open_with_delivery(
            MemoryStore::default(),
            Accounts::new(),
            routing.clone(),
            move |url, _| {
                let mut relays = relays_for_delivery.lock().unwrap();
                relays
                    .entry(url.clone())
                    .or_insert_with(|| {
                        let (records, _) = mpsc::unbounded_channel();
                        Relay::new(url, Arc::clone(&transport), sink(records))
                    })
                    .clone()
            },
            discarded(),
        )
        .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([offline.clone()])),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();

        let first = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (first_writes, _first_written) = mpsc::unbounded_channel();
        let (_first_incoming, first_received) = mpsc::channel(1);
        assert!(
            first
                .send(TransportSession {
                    writer: Arc::new(TestWriter(first_writes)),
                    incoming: first_received,
                    completion: Box::pin(async {}),
                })
                .is_ok()
        );

        routing.install(Routers::new().with(StaticRelay(later)));
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn gives_up_locally_after_twenty_attempts_and_keeps_late_relay_facts() {
        let event: Event = EventBuilder::new(Kind::TextNote, "give up")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let accepted_relay = RelayUrl::parse("wss://accepted.example").unwrap();
        let unreachable_relay = RelayUrl::parse("wss://unreachable.example").unwrap();
        let (accepted_connects, mut accepted_requested) = mpsc::unbounded_channel();
        let (unreachable_connects, mut unreachable_requested) = mpsc::unbounded_channel();
        let (records, _) = mpsc::unbounded_channel();
        let accepted_runtime = Relay::new(
            accepted_relay.clone(),
            Arc::new(TestTransport(accepted_connects)),
            sink(records),
        );
        let (records, _) = mpsc::unbounded_channel();
        let unreachable_runtime = Relay::new(
            unreachable_relay.clone(),
            Arc::new(TestTransport(unreachable_connects)),
            sink(records),
        );
        let accepted_for_delivery = accepted_relay.clone();
        let unreachable_for_delivery = unreachable_runtime.clone();
        let store = MemoryStore::default();
        let publications = Publications::open_with_delivery(
            store.clone(),
            Accounts::new(),
            Routing::new(),
            move |relay, _| {
                if relay == accepted_for_delivery {
                    accepted_runtime.clone()
                } else {
                    unreachable_for_delivery.clone()
                }
            },
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([
                            accepted_relay.clone(),
                            unreachable_relay.clone(),
                        ])),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();

        let keep_connection = unreachable_runtime.request(vec![Filter::new().kind(Kind::TextNote)]);

        for attempt in 1..=20 {
            let connection = tokio::time::timeout(
                std::time::Duration::from_secs(1),
                unreachable_requested.recv(),
            )
            .await
            .unwrap()
            .unwrap();
            let (writes, mut written) = mpsc::unbounded_channel();
            let (incoming, received) = mpsc::channel(1);
            assert!(
                connection
                    .send(TransportSession {
                        writer: Arc::new(TestWriter(writes)),
                        incoming: received,
                        completion: Box::pin(async {}),
                    })
                    .is_ok()
            );
            let mut sent_event = None;
            for _ in 0..2 {
                if let OutboundFrame::Event(event) = written.recv().await.unwrap() {
                    sent_event = Some(event);
                }
            }
            let event = sent_event.expect("unreachable relay did not receive EVENT");
            if attempt < 20 {
                drop(incoming);
                continue;
            }
            let late_incoming = incoming;
            assert!(
                !publications
                    .publication(id)
                    .unwrap()
                    .answers
                    .contains_key(&unreachable_relay)
            );

            let connection =
                tokio::time::timeout(std::time::Duration::from_secs(1), accepted_requested.recv())
                    .await
                    .unwrap()
                    .unwrap();
            let (writes, mut written) = mpsc::unbounded_channel();
            let (incoming, received) = mpsc::channel(1);
            assert!(
                connection
                    .send(TransportSession {
                        writer: Arc::new(TestWriter(writes)),
                        incoming: received,
                        completion: Box::pin(async {}),
                    })
                    .is_ok()
            );
            let accepted_event = match written.recv().await.unwrap() {
                OutboundFrame::Event(event) => event,
                frame => panic!("expected EVENT, got {frame:?}"),
            };
            incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: accepted_event.id,
                    accepted: true,
                    message: Some("stored".into()),
                }))
                .await
                .unwrap();

            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                loop {
                    if matches!(
                        publications
                            .publication(id)
                            .unwrap()
                            .answers
                            .get(&accepted_relay),
                        Some(RelayAnswer::Accepted { .. })
                    ) {
                        return;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();

            assert!(!matches!(
                tokio::time::timeout(std::time::Duration::from_millis(50), written.recv()).await,
                Ok(Some(OutboundFrame::Event(_)))
            ));
            late_incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: event.id,
                    accepted: true,
                    message: Some("late stored".into()),
                }))
                .await
                .unwrap();

            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                loop {
                    if matches!(
                        publications.publication(id).unwrap().answers.get(&unreachable_relay),
                        Some(RelayAnswer::Accepted { message, .. }) if message == "late stored"
                    ) {
                        return;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert!(matches!(
                store.load().unwrap()[0].answers.get(&unreachable_relay),
                Some(RelayAnswer::Accepted { message, .. }) if message == "late stored"
            ));

            drop(late_incoming);
            let connection = tokio::time::timeout(
                std::time::Duration::from_secs(1),
                unreachable_requested.recv(),
            )
            .await
            .unwrap()
            .unwrap();
            let (writes, mut written) = mpsc::unbounded_channel();
            let (incoming, received) = mpsc::channel(1);
            assert!(
                connection
                    .send(TransportSession {
                        writer: Arc::new(TestWriter(writes)),
                        incoming: received,
                        completion: Box::pin(async {}),
                    })
                    .is_ok()
            );
            assert!(matches!(
                written.recv().await,
                Some(OutboundFrame::Req { .. })
            ));
            assert!(
                tokio::time::timeout(std::time::Duration::from_millis(50), written.recv())
                    .await
                    .is_err()
            );
            drop(incoming);
            drop(keep_connection);
            return;
        }
        panic!("unreachable relay never made twenty attempts");
    }

    #[tokio::test]
    async fn stop_cancels_waiting_signing_without_freezing_late_answers() {
        let keys = Keys::generate();
        let signed = EventBuilder::new(Kind::TextNote, "stop")
            .finalize(&keys)
            .unwrap();
        let unsigned = Event {
            sig: None,
            ..signed.into()
        };
        let relay_url = RelayUrl::parse("wss://stop.example").unwrap();
        let accounts = Accounts::new();
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport(connects));
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::new(relay_url.clone(), transport, sink(records));
        let publications = Publications::open_with_delivery(
            MemoryStore::default(),
            accounts.clone(),
            Routing::new(),
            move |_, _| relay.clone(),
            discarded(),
        )
        .unwrap();
        let id = publications
            .publish(
                EventRecord::new(Arc::new(unsigned), BTreeMap::new()),
                ResolvedScope::from(Scope {
                    account: Update::set(Some(keys.public_key())),
                    sources: Sources {
                        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
                        ..Default::default()
                    },
                }),
            )
            .unwrap();
        publications.stop(id).unwrap();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys)))
            .unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), requested.recv())
                .await
                .is_err()
        );

        publications
            .answer(
                id,
                relay_url.clone(),
                RelayAnswer::Accepted {
                    message: "late".into(),
                    at: Timestamp::from_secs(9),
                },
            )
            .unwrap();
        assert!(matches!(
            publications.publication(id).unwrap().answers.get(&relay_url),
            Some(RelayAnswer::Accepted { message, .. }) if message == "late"
        ));
    }
}
