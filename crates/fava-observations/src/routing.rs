use lru::LruCache;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Arc;

use super::selection::Generation;
use fava_primitives::{
    EventId, FilterIndex, FilterSnapshot, FilterTagMask, PreparedEvent, RelayUrl,
};

pub(super) struct Routing {
    filters: BTreeMap<usize, Registration>,
    next_context: usize,
    scopes: BTreeMap<Option<BTreeSet<RelayUrl>>, usize>,
    contexts: BTreeMap<usize, Context>,
    relay_contexts: BTreeMap<RelayUrl, BTreeSet<usize>>,
    unscoped: Option<usize>,
    completed: LruCache<(EventId, usize), u64>,
}

struct Context {
    scope: Option<BTreeSet<RelayUrl>>,
    references: usize,
    epoch: u64,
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
    epoch: u64,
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
                    epoch: 0,
                    index: FilterIndex::new(),
                },
            );
            id
        };
        let context_state = self.contexts.get_mut(&context).unwrap();
        context_state.references += 1;
        context_state.epoch += 1;
        let epoch = context_state.epoch;
        context_state
            .index
            .insert(view, filters.iter().map(|f| (**f).clone()).collect());
        self.filters.insert(
            view,
            Registration {
                generation,
                context,
                epoch,
            },
        );
    }

    pub fn generation(&self, view: usize) -> Generation {
        self.filters[&view].generation
    }

    #[cfg(test)]
    pub fn view_epoch(&self, view: usize) -> Option<u64> {
        self.filters.get(&view).map(|reg| reg.epoch)
    }

    pub fn remove(&mut self, view: usize) {
        if let Some(entries) = self.filters.remove(&view) {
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

    /// Returns eligible `(context, since_epoch)` pairs that have views registered after the last
    /// completed epoch for `event`. Contexts whose current epoch is already completed are omitted.
    pub fn pending(&mut self, event: EventId, relays: &BTreeSet<RelayUrl>) -> Vec<(usize, u64)> {
        let mut eligible = BTreeSet::new();
        eligible.extend(self.unscoped);
        for relay in relays {
            if let Some(contexts) = self.relay_contexts.get(relay) {
                eligible.extend(contexts);
            }
        }
        eligible
            .into_iter()
            .filter_map(|context| {
                let current_epoch = self.contexts.get(&context)?.epoch;
                let completed_epoch = self.completed.get(&(event, context)).copied().unwrap_or(0);
                (completed_epoch < current_epoch).then_some((context, completed_epoch))
            })
            .collect()
    }

    /// Union of active single-letter tag predicates across `contexts`.
    pub fn tag_mask(&self, contexts: &[(usize, u64)]) -> FilterTagMask {
        let mut mask = FilterTagMask::EMPTY;
        for &(context, _) in contexts {
            if let Some(ctx) = self.contexts.get(&context) {
                mask = mask.union(ctx.index.tag_mask());
            }
        }
        mask
    }

    /// Drops the routing memo of an event that left the observations, so a later arrival of the
    /// same event (a stopped publication confirmed by a relay, a restored version) is routed again.
    pub fn forget(&mut self, event: EventId) {
        for context in self.contexts.keys() {
            self.completed.pop(&(event, *context));
        }
    }

    pub fn complete(&mut self, event: EventId, contexts: &[(usize, u64)]) {
        for &(context, _) in contexts {
            if let Some(ctx) = self.contexts.get(&context) {
                self.completed.put((event, context), ctx.epoch);
            }
        }
    }

    pub fn matching(
        &self,
        prepared: &PreparedEvent<'_>,
        contexts: &[(usize, u64)],
        holders: Option<&BTreeSet<usize>>,
    ) -> BTreeMap<usize, Vec<usize>> {
        let mut matching = BTreeMap::<usize, Vec<usize>>::new();
        for &(context, since_epoch) in contexts {
            let found = self.contexts[&context]
                .index
                .matching_slots(prepared, |view| {
                    holders.is_some_and(|holders| holders.contains(view))
                        || self
                            .filters
                            .get(view)
                            .is_none_or(|reg| reg.epoch <= since_epoch)
                });
            matching.extend(found);
        }
        matching
    }
}
