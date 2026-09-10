//! NIP-65 discovery owned by each Outbox request.
mod support;
use fava_events::{Clock, EventStore, RelayUrl, SystemClock};
use fava_live::{Live, Value};
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, SourceKind};
use fava_routing::{InitialCheck, PublicationRole, RoutePortion, Router, RouterOutput};
use fava_subscriptions::{Subscriptions, SupportingState};
use nostr::nips::nip65::extract_relay_list;
use nostr::prelude::{Event, Filter, Kind, PublicKey};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub struct Outbox<S: EventStore, C: Clock = SystemClock> {
    subscriptions: Subscriptions<S, C>,
    indexers: BTreeSet<RelayUrl>,
    runtime: support::Runtime,
}
impl<S: EventStore, C: Clock> Outbox<S, C> {
    pub fn new(
        subscriptions: &Subscriptions<S, C>,
        indexers: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        Self {
            subscriptions: subscriptions.execution_clone(),
            indexers: indexers.into_iter().collect(),
            runtime: support::Runtime::new(),
        }
    }
    pub fn indexers(&self) -> &BTreeSet<RelayUrl> {
        &self.indexers
    }
    fn subjects(portion: &RoutePortion) -> Vec<(PublicKey, bool)> {
        match portion {
            RoutePortion::Read(read) => read
                .filters()
                .iter()
                .flat_map(|filter| filter.authors.iter().flatten().copied())
                .map(|author| (author, true))
                .collect(),
            RoutePortion::Publication { person, role, .. } => {
                vec![(*person, *role == PublicationRole::Author)]
            }
        }
    }
}
impl<S: EventStore, C: Clock> Router for Outbox<S, C> {
    fn request(&self, portion: &RoutePortion) -> Live<RouterOutput> {
        let Some(_reservation) = self.runtime.reserve() else {
            return Value::new(RouterOutput::new([], InitialCheck::Failed)).live();
        };
        let subjects = Self::subjects(portion);
        if subjects.is_empty() {
            return RouterOutput::fixed([]);
        }
        let supports = subjects
            .iter()
            .map(|(person, _)| {
                self.subscriptions.support(Query::from(
                    [Filter::new().kind(Kind::RelayList).author(*person)],
                    self.indexers.clone(),
                ))
            })
            .collect::<Result<Vec<_>, _>>();
        let Ok(supports) = supports else {
            return Value::new(RouterOutput::new([], InitialCheck::Failed)).live();
        };
        self.runtime
            .request(supports, move |states| calculate(&subjects, states))
    }
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        self.runtime.shutdown()
    }
}
fn calculate(subjects: &[(PublicKey, bool)], states: &[SupportingState<Event>]) -> RouterOutput {
    let mut candidates = BTreeSet::new();
    let mut check = InitialCheck::Succeeded;
    for ((_, write), state) in subjects.iter().zip(states) {
        let result = state.result();
        for value in result.values() {
            candidates.extend(
                extract_relay_list(value.value())
                    .filter(|(_, direction)| {
                        direction.is_none_or(|direction| {
                            if *write {
                                direction.is_write()
                            } else {
                                direction.is_read()
                            }
                        })
                    })
                    .map(|(relay, _)| relay),
            );
        }
        // A cached accepted list is useful immediately. A successful list with
        // no applicable direction is also a completed check for this person.
        if state.failed() {
            check = InitialCheck::Failed;
        } else if result.values().is_empty() {
            let relays: Vec<_> = result
                .sources()
                .iter()
                .filter(|source| matches!(source.kind(), SourceKind::Relay { .. }))
                .collect();
            if relays.iter().any(|source| source.failure().is_some()) {
                check = InitialCheck::Failed;
            } else if !relays.iter().all(|source| {
                matches!(
                    source.initial_response(),
                    InitialResponse::Processed {
                        outcome: InitialResponseOutcome::Succeeded,
                        ..
                    }
                )
            }) && check != InitialCheck::Failed
            {
                check = InitialCheck::Checking;
            } else if relays.is_empty()
                && result
                    .sources()
                    .iter()
                    .any(|source| source.failure().is_some())
            {
                check = InitialCheck::Failed;
            }
        }
    }
    RouterOutput::new(candidates, check)
}
