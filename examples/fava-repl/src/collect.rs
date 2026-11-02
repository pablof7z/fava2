//! Event collection, for modules that read a selected set.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use std::time::Duration;

use fava::{FilterInput, Scoped, SubscribeBuilder, Subscription};
use fava_live::{Changes, Live, Value};
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey, RelayUrl};

/// What the relays said to a subscription, as its callbacks heard it.
#[derive(Clone, Default)]
pub struct Heard {
    /// Relays that sent EOSE; a reconnect does not clear it.
    pub eose: BTreeSet<RelayUrl>,
    /// Relays that closed a request, with their message.
    pub closed: BTreeMap<RelayUrl, String>,
    /// Relays not asked because a recent check covers what was wanted from them.
    pub skipped: BTreeSet<RelayUrl>,
    /// `EVENT` frames seen on the subscription's requests, repeats included.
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

/// The settings of `fava`'s `SubscribeBuilder` the REPL sets on a collected subscription.
#[derive(Clone)]
pub struct CollectOptions {
    /// How old a relay check may be for the relay not to be asked again.
    pub accepted_staleness: Option<Duration>,
    /// Whether the subscription's requests may share a relay `REQ` with equal ones.
    pub groupable: bool,
}

impl Default for CollectOptions {
    fn default() -> Self {
        Self {
            accepted_staleness: None,
            groupable: true,
        }
    }
}

/// What `Scoped::subscribe` returns in the REPL: Rust's `SubscribeBuilder`, which `.start()`
/// attaches the collector to.
#[derive(Clone)]
pub struct Subscribing {
    pub scoped: Scoped,
    pub filters: Vec<Filter>,
    pub options: CollectOptions,
}

impl Subscribing {
    pub fn start(&self) -> Collection {
        collect_events(&self.scoped, self.filters.clone(), self.options.clone())
    }

    /// The `fava::SubscribeBuilder` this value describes, with its settings and no callbacks:
    /// what a module that starts subscriptions itself (`Feed::new`) takes.
    pub fn builder(&self) -> SubscribeBuilder {
        let mut builder = self
            .scoped
            .subscribe(self.filters.clone())
            .groupable(self.options.groupable);
        if let Some(staleness) = self.options.accepted_staleness {
            builder = builder.accepted_staleness(staleness);
        }
        builder
    }
}

/// Collects this command's incremental subscription into an ordered view, and records what its
/// relays say. The callback edits the ID map; ordering is computed when the command reads it.
pub fn collect_events(
    scope: &Scoped,
    filters: impl Into<FilterInput>,
    options: CollectOptions,
) -> Collection {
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
    let mut builder = scope
        .subscribe(filters)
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
    builder = builder.groupable(options.groupable);
    if let Some(staleness) = options.accepted_staleness {
        builder = builder.accepted_staleness(staleness);
    }
    (builder.start(), output, conversation)
}

/// Builds the current live filter input for an author set. Replacing `authors`
/// refilters the existing subscription instead of opening another read path.
pub fn live_author_filters(kind: Kind, authors: Live<BTreeSet<PublicKey>>) -> FilterInput {
    FilterInput::live(
        authors.map(move |authors| vec![Filter::new().kind(kind).authors(authors.iter().copied())]),
    )
}
