//! Relay hints and accepted occurrences owned by each router request.
mod support;
use fava_events::{Clock, EventStore, RelayUrl, SystemClock};
use fava_live::{Live, Value};
use fava_queries::Query;
use fava_routing::{InitialCheck, RoutePortion, Router, RouterOutput};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{EventId, Filter};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub struct RelayHints<S: EventStore, C: Clock = SystemClock> {
    subscriptions: Subscriptions<S, C>,
    relays: BTreeSet<RelayUrl>,
    runtime: support::Runtime,
}
impl<S: EventStore, C: Clock> RelayHints<S, C> {
    pub fn new(
        subscriptions: &Subscriptions<S, C>,
        relays: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        Self {
            subscriptions: subscriptions.execution_clone(),
            relays: relays.into_iter().collect(),
            runtime: support::Runtime::new(),
        }
    }
}
impl<S: EventStore, C: Clock> Router for RelayHints<S, C> {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput> {
        let Some(_reservation) = self.runtime.reserve() else {
            return Value::new(RouterOutput::new([], InitialCheck::Failed)).live();
        };
        let mut hints = self.relays.clone();
        let ids: BTreeSet<_> = match portion {
            RoutePortion::Read(read) => {
                hints.extend(
                    read.event_references()
                        .iter()
                        .flat_map(|reference| reference.relays.iter().cloned()),
                );
                read.filters()
                    .iter()
                    .flat_map(|filter| filter.ids.iter().flatten().copied())
                    .collect()
            }
            RoutePortion::Publication { request, .. } => request
                .tags()
                .iter()
                .filter_map(|tag| {
                    let values = tag.as_slice();
                    if matches!(values.first().map(String::as_str), Some("e" | "a"))
                        && let Some(relay) =
                            values.get(2).and_then(|relay| RelayUrl::parse(relay).ok())
                    {
                        hints.insert(relay);
                    }
                    (values.first().map(String::as_str) == Some("e"))
                        .then(|| values.get(1).and_then(|id| EventId::parse(id).ok()))
                        .flatten()
                })
                .collect(),
        };
        if ids.is_empty() {
            return RouterOutput::fixed(hints);
        }
        let support = self
            .subscriptions
            .support(Query::from([Filter::new().ids(ids)], []));
        let Ok(support) = support else {
            return Value::new(RouterOutput::new(hints, InitialCheck::Failed)).live();
        };
        self.runtime.request(vec![support], move |states| {
            let mut candidates = hints.clone();
            let mut check = InitialCheck::Succeeded;
            for state in states {
                candidates.extend(
                    state
                        .result()
                        .values()
                        .iter()
                        .flat_map(|value| value.associations())
                        .filter_map(|association| association.accepted_record())
                        .flat_map(|record| record.occurrences().iter().cloned()),
                );
                if state.failed()
                    || state
                        .result()
                        .sources()
                        .iter()
                        .any(|source| source.failure().is_some())
                {
                    check = InitialCheck::Failed;
                }
            }
            RouterOutput::new(candidates, check)
        })
    }
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.runtime.shutdown()
    }
}
