use lru::LruCache;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Arc;

use super::selection::Generation;
use fava_primitives::{EventId, FilterIndex, FilterSnapshot, PreparedEvent, RelayUrl};

pub(super) struct Routing {
    filters: BTreeMap<usize, Registration>,
    next_context: usize,
    scopes: BTreeMap<Option<BTreeSet<RelayUrl>>, usize>,
    contexts: BTreeMap<usize, Context>,
    relay_contexts: BTreeMap<RelayUrl, BTreeSet<usize>>,
    unscoped: Option<usize>,
    completed: LruCache<(EventId, usize), ()>,
}

struct Context {
    scope: Option<BTreeSet<RelayUrl>>,
    references: usize,
    index: FilterIndex<usize>,
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            filters: BTreeMap::new(),
            next_context: 0,
            scopes: BTreeMap::new(),
            contexts: BTreeMap::new(),
            relay_contexts: BTreeMap::new(),
            unscoped: None,
            completed: LruCache::new(NonZeroUsize::new(16_384).unwrap()),
        }
    }
}

struct Registration {
    generation: Generation,
    context: usize,
}

impl Routing {
    pub fn insert(
        &mut self,
        view: usize,
        generation: Generation,
        filters: &[Arc<FilterSnapshot>],
        scope: Option<&BTreeSet<RelayUrl>>,
    ) {
        self.remove(view);
        self.completed.clear();
        let scope = scope.cloned();
        let context = if let Some(id) = self.scopes.get(&scope) {
            *id
        } else {
            let id = self.next_context;
            self.next_context += 1;
            if let Some(relays) = &scope {
                for relay in relays {
                    self.relay_contexts
                        .entry(relay.clone())
                        .or_default()
                        .insert(id);
                }
            } else {
                self.unscoped = Some(id);
            }
            self.scopes.insert(scope.clone(), id);
            self.contexts.insert(
                id,
                Context {
                    scope,
                    references: 0,
                    index: FilterIndex::new(),
                },
            );
            id
        };
        let context_state = self.contexts.get_mut(&context).unwrap();
        context_state.references += 1;
        context_state
            .index
            .insert(view, filters.iter().map(|f| (**f).clone()).collect());
        self.filters.insert(
            view,
            Registration {
                generation,
                context,
            },
        );
    }

    pub fn generation(&self, view: usize) -> Generation {
        self.filters[&view].generation
    }

    pub fn remove(&mut self, view: usize) {
        if let Some(entries) = self.filters.remove(&view) {
            self.completed.clear();
            let context = self.contexts.get_mut(&entries.context).unwrap();
            context.index.remove(&view);
            context.references -= 1;
            if context.references == 0 {
                let context = self.contexts.remove(&entries.context).unwrap();
                self.scopes.remove(&context.scope);
                if let Some(relays) = context.scope {
                    for relay in relays {
                        let ids = self.relay_contexts.get_mut(&relay).unwrap();
                        ids.remove(&entries.context);
                        if ids.is_empty() {
                            self.relay_contexts.remove(&relay);
                        }
                    }
                } else {
                    self.unscoped = None;
                }
            }
        }
    }

    pub fn pending(&mut self, event: EventId, relays: &BTreeSet<RelayUrl>) -> Vec<usize> {
        let mut eligible = BTreeSet::new();
        eligible.extend(self.unscoped);
        for relay in relays {
            if let Some(contexts) = self.relay_contexts.get(relay) {
                eligible.extend(contexts);
            }
        }
        eligible
            .into_iter()
            .filter(|context| self.completed.get(&(event, *context)).is_none())
            .collect()
    }

    /// Drops the routing memo of an event that left the observations, so a later arrival of the
    /// same event (a stopped publication confirmed by a relay, a restored version) is routed again.
    pub fn forget(&mut self, event: EventId) {
        for context in self.contexts.keys() {
            self.completed.pop(&(event, *context));
        }
    }

    pub fn complete(&mut self, event: EventId, contexts: &[usize]) {
        for context in contexts {
            self.completed.put((event, *context), ());
        }
    }

    pub fn matching(
        &self,
        prepared: &PreparedEvent<'_>,
        contexts: &[usize],
        holders: Option<&BTreeSet<usize>>,
    ) -> BTreeMap<usize, Vec<usize>> {
        let mut matching = BTreeMap::<usize, Vec<usize>>::new();
        for context in contexts {
            let found = self.contexts[context]
                .index
                .matching_slots(prepared, |view| {
                    holders.is_some_and(|holders| holders.contains(view))
                });
            matching.extend(found);
        }
        matching
    }
}
