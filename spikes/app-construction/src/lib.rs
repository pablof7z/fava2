//! Backend-erased construction of Fava's existing domain owners.
//!
//! `App` is one concrete caller-facing type. Storage and clock choices are
//! erased privately before constructing the existing `Events`, `Publications`,
//! and `Fava` owners; this crate adds neither mirrored state nor an executor.

use std::any::{Any, type_name};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava::Fava;
use fava_accounts::Accounts;
use fava_events::{
    Clock, EventStore, EventStoreDecision, EventStoreMutation, EventStoreTransactionError, Events,
    EventsSnapshot,
};
use fava_publications::{
    Publication, PublicationId, PublicationState, PublicationStore, PublicationStoreState,
    Publications, PublicationsCondition, StoreCommit, StoreFailure,
};
use fava_routing::{Route, Routers};
use nostr::types::Timestamp;

pub use fava_publications::{PublicationInput, PublishError, WriteRelays};
pub use fava_queries::Query;
pub use fava_subscriptions::Subscription;

type Runtime = Fava<ErasedPublicationStore, ErasedEventStore, ErasedClock>;
type RuntimePublication = Publication<ErasedPublicationStore, ErasedEventStore, ErasedClock>;

/// A backend failure whose original concrete payload remains available.
///
/// The wrapper supplies diagnostics required at the erased boundary without
/// imposing `Clone`, `Debug`, `Display`, or `std::error::Error` on the backend.
pub struct StorageError {
    type_name: &'static str,
    payload: Box<dyn Any + Send + Sync>,
}

impl StorageError {
    fn new<E: Send + Sync + 'static>(error: E) -> Self {
        Self {
            type_name: type_name::<E>(),
            payload: Box::new(error),
        }
    }

    /// Borrows the original backend error when its concrete type is known.
    pub fn downcast_ref<E: Send + Sync + 'static>(&self) -> Option<&E> {
        self.payload.downcast_ref()
    }

    /// Recovers ownership of the original backend error.
    pub fn downcast<E: Send + Sync + 'static>(self) -> Result<Box<E>, Self> {
        if self.payload.is::<E>() {
            Ok(self
                .payload
                .downcast()
                .expect("payload type was checked before downcast"))
        } else {
            Err(self)
        }
    }
}

impl fmt::Debug for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StorageError")
            .field("payload_type", &self.type_name)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} storage failure", self.type_name)
    }
}

impl std::error::Error for StorageError {}

/// Failure while assembling existing Fava owners.
#[derive(Debug)]
pub enum AppBuildError {
    Events(StorageError),
    Publications(StoreFailure),
}

impl fmt::Display for AppBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Events(error) => write!(formatter, "Events construction failed: {error}"),
            Self::Publications(error) => {
                write!(formatter, "Publications construction failed: {error}")
            }
        }
    }
}

impl std::error::Error for AppBuildError {}

trait EventStoreBackend: Send + Sync {
    fn read(&self) -> Result<EventsSnapshot, StorageError>;

    fn transact(
        &self,
        decide: &mut dyn FnMut(&EventsSnapshot) -> ErasedEventStoreDecision,
    ) -> Result<(), EventStoreTransactionError<StorageError>>;
}

enum ErasedEventStoreDecision {
    Commit(Box<EventStoreMutation>),
    NoChange,
}

struct EventStoreBackendImpl<S>(S);

impl<S: EventStore> EventStoreBackend for EventStoreBackendImpl<S> {
    fn read(&self) -> Result<EventsSnapshot, StorageError> {
        self.0.read().map_err(StorageError::new)
    }

    fn transact(
        &self,
        decide: &mut dyn FnMut(&EventsSnapshot) -> ErasedEventStoreDecision,
    ) -> Result<(), EventStoreTransactionError<StorageError>> {
        self.0
            .transact(|snapshot| match decide(snapshot) {
                ErasedEventStoreDecision::Commit(mutation) => EventStoreDecision::Commit {
                    mutation,
                    output: (),
                },
                ErasedEventStoreDecision::NoChange => EventStoreDecision::NoChange(()),
            })
            .map_err(|error| match error {
                EventStoreTransactionError::NotCommitted(error) => {
                    EventStoreTransactionError::NotCommitted(StorageError::new(error))
                }
                EventStoreTransactionError::Indeterminate(error) => {
                    EventStoreTransactionError::Indeterminate(StorageError::new(error))
                }
            })
    }
}

#[derive(Clone)]
struct ErasedEventStore(Arc<dyn EventStoreBackend>);

impl ErasedEventStore {
    fn new<S: EventStore>(store: S) -> Self {
        Self(Arc::new(EventStoreBackendImpl(store)))
    }
}

impl EventStore for ErasedEventStore {
    type Error = StorageError;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        self.0.read()
    }

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        let mut decide = Some(decide);
        let mut output = None;
        self.0.transact(&mut |snapshot| {
            let decision = decide
                .take()
                .expect("an EventStore decision callback is evaluated once")(
                snapshot
            );
            match decision {
                EventStoreDecision::Commit {
                    mutation,
                    output: value,
                } => {
                    output = Some(value);
                    ErasedEventStoreDecision::Commit(mutation)
                }
                EventStoreDecision::NoChange(value) => {
                    output = Some(value);
                    ErasedEventStoreDecision::NoChange
                }
            }
        })?;
        Ok(output.expect("a successful EventStore transaction evaluates its decision"))
    }
}

trait PublicationStoreBackend: Send + Sync {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure>;
    fn commit(&self, next: PublicationStoreState) -> StoreCommit;
}

struct PublicationStoreBackendImpl<P>(P);

impl<P: PublicationStore> PublicationStoreBackend for PublicationStoreBackendImpl<P> {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        self.0.read()
    }

    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        self.0.commit(next)
    }
}

#[derive(Clone)]
struct ErasedPublicationStore(Arc<dyn PublicationStoreBackend>);

impl ErasedPublicationStore {
    fn new<P: PublicationStore>(store: P) -> Self {
        Self(Arc::new(PublicationStoreBackendImpl(store)))
    }
}

impl PublicationStore for ErasedPublicationStore {
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        self.0.read()
    }

    fn commit(&self, next: PublicationStoreState) -> StoreCommit {
        self.0.commit(next)
    }
}

trait ClockBackend: Send + Sync {
    fn now(&self) -> Timestamp;
    fn wait_until(&self, deadline: Timestamp)
    -> Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
}

struct ClockBackendImpl<C>(C);

impl<C: Clock> ClockBackend for ClockBackendImpl<C> {
    fn now(&self) -> Timestamp {
        self.0.now()
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.0.wait_until(deadline)
    }
}

#[derive(Clone)]
struct ErasedClock(Arc<dyn ClockBackend>);

impl ErasedClock {
    fn new<C: Clock>(clock: C) -> Self {
        Self(Arc::new(ClockBackendImpl(clock)))
    }
}

impl Clock for ErasedClock {
    fn now(&self) -> Timestamp {
        self.0.now()
    }

    fn wait_until(
        &self,
        deadline: Timestamp,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.0.wait_until(deadline)
    }
}

/// One backend-neutral application assembly around the existing Fava owners.
pub struct App {
    runtime: Runtime,
}

impl App {
    /// Constructs one assembly from caller-selected stores, clock, and routers.
    pub fn new<P, S, C>(
        event_store: S,
        publication_store: P,
        clock: C,
        routers: Routers,
    ) -> Result<Self, AppBuildError>
    where
        P: PublicationStore,
        S: EventStore,
        C: Clock,
    {
        let accounts = Accounts::new();
        let events =
            Events::with_clock(ErasedEventStore::new(event_store), ErasedClock::new(clock))
                .map_err(AppBuildError::Events)?;
        let publications = Publications::with_clock(
            ErasedPublicationStore::new(publication_store),
            accounts.clone(),
            events.clone(),
        )
        .map_err(AppBuildError::Publications)?;
        Ok(Self {
            runtime: Fava::with_routing(accounts, events, publications, routers),
        })
    }

    /// Runs a typed query through the real retained Subscriptions owner.
    pub fn subscribe<T>(&self, query: Query<T>) -> Result<Subscription<T>, StorageError>
    where
        T: Send + Sync + 'static,
    {
        self.runtime.subscribe(query)
    }

    /// Retains a real publication operation in the real Publications owner.
    pub fn publish(&self, input: PublicationInput) -> Result<AppPublication, PublishError> {
        self.runtime
            .publish(input)
            .map(AppPublication::from_runtime)
    }

    /// Reattaches to an existing retained publication identity.
    pub fn publication(&self, id: PublicationId) -> Option<AppPublication> {
        self.runtime
            .publication(id)
            .map(AppPublication::from_runtime)
    }

    /// Requests shutdown of the existing assembly.
    ///
    /// The current production API does not acknowledge task completion or
    /// backend ownership release.
    pub fn shutdown(&self) {
        self.runtime.shutdown();
    }
}

/// Backend-neutral wrapper around one real retained publication handle.
#[derive(Clone)]
pub struct AppPublication {
    inner: RuntimePublication,
}

impl AppPublication {
    fn from_runtime(inner: RuntimePublication) -> Self {
        Self { inner }
    }

    pub fn id(&self) -> PublicationId {
        self.inner.id()
    }

    pub fn current(&self) -> Option<PublicationState> {
        self.inner.current()
    }

    pub fn condition(&self) -> PublicationsCondition {
        self.inner.condition()
    }

    pub fn route(&self) -> Option<Route> {
        self.inner.route()
    }

    pub fn subscribe_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.inner.subscribe_changes()
    }

    /// Waits for a state-change wake. Callers reread complete state afterward.
    pub async fn changed(&self) -> bool {
        self.inner.changed().await
    }
}

#[cfg(test)]
mod erasure_contract {
    use std::cell::Cell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, Ordering};

    use fava_event_store_memory::MemoryEventStore;
    use fava_events::{
        EventStore, EventStoreDecision, EventStoreTransactionError, EventsSnapshot, ManualClock,
    };
    use fava_publications::MemoryPublicationStore;
    use fava_routing::Routers;
    use nostr::types::Timestamp;

    use super::{App, AppBuildError, ErasedEventStore};

    struct NativeFailure {
        code: u8,
    }

    #[derive(Clone)]
    struct BoundaryStore {
        mode: Arc<AtomicU8>,
    }

    impl BoundaryStore {
        fn new(mode: u8) -> Self {
            Self {
                mode: Arc::new(AtomicU8::new(mode)),
            }
        }
    }

    impl EventStore for BoundaryStore {
        type Error = NativeFailure;

        fn read(&self) -> Result<EventsSnapshot, Self::Error> {
            match self.mode.load(Ordering::SeqCst) {
                3 => Err(NativeFailure { code: 3 }),
                _ => Ok(EventsSnapshot::default()),
            }
        }

        fn transact<T>(
            &self,
            decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
        ) -> Result<T, EventStoreTransactionError<Self::Error>> {
            let output = match decide(&EventsSnapshot::default()) {
                EventStoreDecision::Commit { output, .. }
                | EventStoreDecision::NoChange(output) => output,
            };
            match self.mode.load(Ordering::SeqCst) {
                1 => Err(EventStoreTransactionError::NotCommitted(NativeFailure {
                    code: 1,
                })),
                2 => Err(EventStoreTransactionError::Indeterminate(NativeFailure {
                    code: 2,
                })),
                _ => Ok(output),
            }
        }
    }

    #[test]
    fn actual_erasure_accepts_borrowed_non_send_output_and_closure() {
        let erased = ErasedEventStore::new(MemoryEventStore::new());
        let cell = Cell::new(4);
        let borrowed = &cell;

        let returned = erased
            .transact(|_| {
                borrowed.set(9);
                EventStoreDecision::NoChange(borrowed)
            })
            .expect("the erased transaction succeeds");

        assert!(std::ptr::eq(returned, borrowed));
        assert_eq!(returned.get(), 9);
    }

    #[test]
    fn actual_erasure_preserves_transaction_status_and_native_payload() {
        for (mode, expected_indeterminate) in [(1, false), (2, true)] {
            let erased = ErasedEventStore::new(BoundaryStore::new(mode));
            let error = erased
                .transact(|_| EventStoreDecision::NoChange(()))
                .expect_err("configured transaction failure crosses erasure");
            let native = match error {
                EventStoreTransactionError::NotCommitted(error) => {
                    assert!(!expected_indeterminate);
                    error
                }
                EventStoreTransactionError::Indeterminate(error) => {
                    assert!(expected_indeterminate);
                    error
                }
            };
            assert_eq!(
                native
                    .downcast_ref::<NativeFailure>()
                    .expect("original non-trait error payload survives")
                    .code,
                mode
            );
        }
    }

    #[tokio::test]
    async fn app_construction_returns_the_native_non_trait_error() {
        let result = App::new(
            BoundaryStore::new(3),
            MemoryPublicationStore::new(),
            ManualClock::new(Timestamp::from_secs(1)),
            Routers::new(),
        );
        let error = match result {
            Ok(_) => panic!("configured Events construction must fail"),
            Err(AppBuildError::Events(error)) => error,
            Err(AppBuildError::Publications(_)) => panic!("wrong construction boundary failed"),
        };
        assert_eq!(
            error
                .downcast_ref::<NativeFailure>()
                .expect("App returns the original backend payload")
                .code,
            3
        );
    }
}
