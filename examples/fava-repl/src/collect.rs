//! Event collection, for modules that read a selected set.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use std::time::Duration;

use fava::{Fava, Filter, SubscribeBuilder, Subscription};
use fava_live::{Changes, Live, Value};
use fava_primitives::{Event, EventId, FilterSnapshot, RelayUrl};

/// What the relays said to a subscription, as its callbacks heard it.
#[derive(Clone, Default)]
pub struct Heard {
    /// Relays that sent EOSE; a reconnect does not clear it.
    pub eose: BTreeSet<RelayUrl>,
    /// Relays that closed a request, with their message.
    pub closed: BTreeMap<RelayUrl, String>,
    /// Relays not asked because a recent check covers what was wanted from them.
    pub skipped: BTreeSet<RelayUrl>,
    /// Verified events seen on the subscription's requests, repeats included.
    pub events_seen: u64,
}

/// The record the subscription's callbacks fill, and the revision that wakes whoever watches it.
pub struct Conversation {
    heard: Mutex<Heard>,
    revision: Value<u64>,
}

impl Conversation {
    fn new() -> Self {
        Self {
            heard: Mutex::new(Heard::default()),
            revision: Value::new(0),
        }
    }

    fn record(&self, edit: impl FnOnce(&mut Heard)) {
        edit(&mut self.heard.lock().expect("REPL conversation poisoned"));
        let _ = self.revision.set(self.revision.snapshot().wrapping_add(1));
    }

    pub fn heard(&self) -> Heard {
        self.heard
            .lock()
            .expect("REPL conversation poisoned")
            .clone()
    }

    pub fn changes(&self) -> Changes {
        self.revision.live().changes()
    }
}

/// The subscription, its ordered events, and what its relays said.
pub type Collection = (Subscription, Live<Arc<[Arc<Event>]>>, Arc<Conversation>);

/// What `Fava::subscribe` returns in the REPL: Rust's `SubscribeBuilder`, which `.start()`
/// attaches the collector to. The builder carries every setting chained on it; the filters, the
/// staleness and `groupable` are also kept to show.
#[derive(Clone)]
pub struct Subscribing {
    builder: SubscribeBuilder,
    accepted_staleness: Option<Duration>,
    groupable: bool,
    close_on_eose: bool,
    skip_cache: bool,
}

impl Subscribing {
    /// `fava.subscribe(filters)`.
    pub fn new(fava: &Fava, filters: impl Into<Vec<Filter>>) -> Self {
        Self::from_builder(fava.subscribe(filters))
    }

    /// A library-provided native subscription description, collected and drawn normally.
    pub fn from_builder(builder: SubscribeBuilder) -> Self {
        Self {
            builder,
            accepted_staleness: None,
            groupable: true,
            close_on_eose: false,
            skip_cache: false,
        }
    }

    /// The same description with `close_on_eose` set.
    #[must_use]
    pub fn close_on_eose(&self) -> Self {
        Self {
            close_on_eose: true,
            ..self.with(SubscribeBuilder::close_on_eose)
        }
    }

    pub const fn closes_on_eose(&self) -> bool {
        self.close_on_eose
    }

    /// The same description with `skip_cache` set.
    #[must_use]
    pub fn skip_cache(&self) -> Self {
        Self {
            skip_cache: true,
            ..self.with(SubscribeBuilder::skip_cache)
        }
    }

    pub const fn skips_cache(&self) -> bool {
        self.skip_cache
    }

    /// The same description after `change` applied to its builder.
    #[must_use]
    pub fn with(&self, change: impl FnOnce(SubscribeBuilder) -> SubscribeBuilder) -> Self {
        Self {
            builder: change(self.builder.clone()),
            ..self.clone()
        }
    }

    /// The same description with `accepted_staleness` set.
    #[must_use]
    pub fn accepted_staleness(&self, staleness: Duration) -> Self {
        Self {
            accepted_staleness: Some(staleness),
            ..self.with(|builder| builder.accepted_staleness(staleness))
        }
    }

    /// The same description with `groupable` set.
    #[must_use]
    pub fn groupable(&self, groupable: bool) -> Self {
        Self {
            groupable,
            ..self.with(|builder| builder.groupable(groupable))
        }
    }

    /// The filters now.
    pub fn filters(&self) -> Vec<FilterSnapshot> {
        self.builder.filters().iter().map(fava::snapshot).collect()
    }

    /// `skip_cache` removes the staleness and makes the subscription not groupable.
    pub const fn staleness(&self) -> Option<Duration> {
        if self.skip_cache {
            None
        } else {
            self.accepted_staleness
        }
    }

    pub const fn is_groupable(&self) -> bool {
        self.groupable && !self.skip_cache
    }

    pub fn start(&self) -> Collection {
        collect_events(self.builder())
    }

    /// The `fava::SubscribeBuilder` this value describes, with its settings and no callbacks:
    /// what `start` collects, and what a module that starts subscriptions itself (`Feed::new`)
    /// takes.
    pub fn builder(&self) -> SubscribeBuilder {
        self.builder.clone()
    }
}

/// Starts `builder` with callbacks that collect its events into an ordered view and record what
/// its relays say. The callback edits the ID map; ordering is computed when the command reads it.
pub fn collect_events(builder: SubscribeBuilder) -> Collection {
    let conversation = Arc::new(Conversation::new());
    let events = Arc::new(Mutex::new(BTreeMap::<EventId, Arc<Event>>::new()));
    let revision = Value::new(0_u64);
    let selected = Arc::clone(&events);
    let output = revision.live().map(move |_| {
        let mut events: Vec<_> = selected
            .lock()
            .expect("REPL events poisoned")
            .values()
            .cloned()
            .collect();
        events.sort_by_key(|event| (Reverse(event.created_at), event.id));
        Arc::from(events)
    });
    let (seen, eose, closed, skipped) = (
        Arc::clone(&conversation),
        Arc::clone(&conversation),
        Arc::clone(&conversation),
        Arc::clone(&conversation),
    );
    let builder = builder
        .on_change(move |change| {
            {
                let mut events = events.lock().expect("REPL events poisoned");
                for id in change.removed {
                    events.remove(&id);
                }
                for event in change.added_or_updated {
                    events.insert(event.id, event);
                }
            }
            revision
                .set(revision.snapshot().wrapping_add(1))
                .expect("REPL events are open");
        })
        .on_event_seen(move |_, _| seen.record(|heard| heard.events_seen += 1))
        .on_eose(move |_, relay| {
            eose.record(|heard| {
                heard.closed.remove(relay);
                heard.skipped.remove(relay);
                heard.eose.insert(relay.clone());
            });
        })
        .on_closed(move |_, relay, message| {
            closed.record(|heard| {
                heard.eose.remove(relay);
                heard.skipped.remove(relay);
                heard.closed.insert(relay.clone(), message.to_owned());
            });
        })
        .on_skipped(move |_, relay| {
            skipped.record(|heard| {
                heard.skipped.insert(relay.clone());
            });
        });
    (builder.start(), output, conversation)
}
