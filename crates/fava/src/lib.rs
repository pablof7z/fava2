//! Thin assembly. Domain owners retain their own state and operations.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_accounts::Accounts;
use fava_event_model::EventRecord;
use fava_events::Events;
use fava_relay::{Relay, Transport};
use fava_routing::Routing;
pub use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
pub use fava_subscriptions::{Demand, Request, Subscription};
use nostr::prelude::{Filter, RelayUrl};
use tokio::sync::mpsc;

struct Inner {
    accounts: Accounts,
    events: Events,
    routing: Routing,
    relays: Mutex<BTreeMap<RelayUrl, Relay>>,
    records: mpsc::UnboundedSender<EventRecord>,
    defaults: Mutex<ResolvedScope>,
}

/// Assembles existing owners and only forwards full relay records to Events.
#[derive(Clone)]
pub struct Fava {
    inner: Arc<Inner>,
    subscriptions: Subscriptions,
}

impl Default for Fava {
    fn default() -> Self {
        Self::new()
    }
}

impl Fava {
    /// Starts the owners needed for event-only use. Relays start only when the
    /// app installs one and a scoped subscription demands it.
    pub fn new() -> Self {
        let (records, mut incoming) = mpsc::unbounded_channel();
        let events = Events::new();
        let inner = Arc::new(Inner {
            accounts: Accounts::new(),
            events: events.clone(),
            routing: Routing::new(),
            relays: Mutex::new(BTreeMap::new()),
            records,
            defaults: Mutex::new(ResolvedScope::default()),
        });
        std::thread::spawn({
            let events = events.clone();
            move || {
                while let Some(record) = incoming.blocking_recv() {
                    events.update(record);
                }
            }
        });
        let relay_owner = {
            let inner = Arc::downgrade(&inner);
            Arc::new(move |url: &RelayUrl| {
                inner.upgrade().and_then(|inner| {
                    inner
                        .relays
                        .lock()
                        .expect("Fava relays lock poisoned")
                        .get(url)
                        .cloned()
                })
            })
        };
        let subscriptions = Subscriptions::new(events, inner.routing.clone(), relay_owner);
        Self {
            inner,
            subscriptions,
        }
    }

    /// Installs one relay owner. Its full records enter Fava's one Events drain.
    pub fn relay(&self, url: RelayUrl, transport: Arc<dyn Transport>) -> Relay {
        let mut relays = self.inner.relays.lock().expect("Fava relays lock poisoned");
        relays
            .entry(url.clone())
            .or_insert_with(|| Relay::new(url, transport, self.inner.records.clone()))
            .clone()
    }

    pub fn accounts(&self) -> Accounts {
        self.inner.accounts.clone()
    }
    pub fn routing(&self) -> Routing {
        self.inner.routing.clone()
    }
    pub fn apply(&self, scope: Scope) {
        self.inner
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .apply(&scope);
    }
    pub fn scoped(&self, scope: Scope) -> Scoped {
        let mut resolved = self
            .inner
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .clone();
        resolved.apply(&scope);
        Scoped {
            subscriptions: self.subscriptions.clone(),
            events: self.inner.events.clone(),
            scope: resolved,
        }
    }
    pub fn default(&self) -> Scoped {
        Scoped {
            subscriptions: self.subscriptions.clone(),
            events: self.inner.events.clone(),
            scope: self
                .inner
                .defaults
                .lock()
                .expect("Fava defaults lock poisoned")
                .clone(),
        }
    }
}

/// A snapshot of configured operation context. All app operations enter here.
#[derive(Clone)]
pub struct Scoped {
    subscriptions: Subscriptions,
    events: Events,
    scope: ResolvedScope,
}
impl Scoped {
    pub fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.events.query(filters, self.scope.cache())
    }
    pub fn count(&self, filters: &[Filter]) -> u64 {
        self.events.count(filters, self.scope.cache())
    }
    pub fn subscribe(&self, request: impl Into<Request>) -> Subscription {
        self.subscriptions.subscribe(request, self.scope.clone())
    }
}
