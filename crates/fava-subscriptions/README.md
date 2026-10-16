# fava-subscriptions

Turns a read request — a fixed set of filters, or a `Live` set that can change later — into one
retained `fava-events` observation plus the relay `Req`s needed to deliver it, all under one
`ResolvedScope`. A live request's filters changing, or routing's chosen destinations changing,
updates that same observation and the same relay demand in place; it is never a second parallel
read path for the same subscription.

This crate owns none of what it reads or sends through: `Events`, `Routing` and each `Relay` are
borrowed, not created here. What it does own is the bookkeeping needed to keep one subscription's
observation, relay demand and background refresh task consistent with each other, and to stop all
of that cleanly when a caller drops every handle that keeps a subscription alive.

## Constructing `Subscriptions`

```text
impl Subscriptions {
    fn new(events: Events, routing: Routing, relay_for: Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>) -> Self
}
```

`events` and `routing` are cheap `Clone` handles this crate borrows for the lifetime of the
`Subscriptions` value — it never constructs its own `Events` or `Routing`. `relay_for` is how this
crate asks its caller for a `Relay` to hold demand on, without itself owning a relay registry: given
a `RelayUrl` and the account a subscription is scoped to, it infallibly returns the `Relay` to hold
demand there. There is no "no relay for this subscription" return value — instead, `relay_for` is
simply never called at all when the scope's `relays()` is `false` or its filters are empty (see
"Subscribing..." below); this crate's own tests pass a `relay_for` that panics via `unreachable!()`
for exactly those cache-only/local-only cases, since the contract guarantees it is never invoked
then.

`fava`'s own assembly passes a closure that looks up or lazily creates a `Relay` in its own
registry (see `fava`'s README for that registry's current shape and the gap around its ownership);
calling `Subscriptions::new` directly with a closure of your own is a real, supported way to use
this crate without depending on `fava` at all. The example below builds the same kind of
lazily-creating registry `fava` builds internally, over a real (if in-memory) `Transport`:

```rust
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_event_model::EventRecord;
use fava_events::Events;
use fava_relay::{
    BoxFuture, RecordSink, Relay, Transport, TransportError, TransportSession, TransportWriter,
};
use fava_routing::Routing;
use fava_subscriptions::Subscriptions;
use nostr::prelude::{PublicKey, RelayUrl};
use tokio::sync::{mpsc, oneshot};

/// A real in-memory `Transport`: every `connect` is queued for a test driver
/// to answer, exactly like a real transport queues a physical connection.
#[derive(Clone)]
struct TestTransport {
    connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
}

impl Transport for TestTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let connects = self.connects.clone();
        Box::pin(async move {
            let (session, opened) = oneshot::channel();
            connects
                .send(session)
                .map_err(|_| TransportError::new("transport stopped"))?;
            opened
                .await
                .map_err(|_| TransportError::new("connection refused"))
        })
    }
    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Ok(None) })
    }
}

struct TestWriter(mpsc::UnboundedSender<fava_relay::OutboundFrame>);

impl TransportWriter for TestWriter {
    fn write(&self, frame: fava_relay::OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(frame);
        Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
    }
}

fn lazy_registry(
    transport: Arc<dyn Transport>,
    records: RecordSink,
) -> Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync> {
    let relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>> = Mutex::new(BTreeMap::new());
    Arc::new(move |url, account| {
        relays
            .lock()
            .unwrap()
            .entry((url.clone(), account))
            .or_insert_with(|| Relay::new(url.clone(), Arc::clone(&transport), Arc::clone(&records)))
            .clone()
    })
}

let (connects, _requested) = mpsc::unbounded_channel();
let transport = Arc::new(TestTransport { connects });
let events = Events::new(None);
let records: RecordSink = {
    let events = events.clone();
    Arc::new(move |record: EventRecord| events.update(record))
};
let relay_for = lazy_registry(transport, records);

let subscriptions = Subscriptions::new(events, Routing::new(), relay_for);
```

The rest of the examples below reuse this `lazy_registry`/`TestTransport` shape.

## `Request`: fixed or live filters

```rust
# use fava_subscriptions::Request;
# use nostr::prelude::{Filter, Kind};
// A plain filter, `Vec<Filter>` or filter array converts into a one-shot, never-changing request.
let fixed: Request = Filter::new().kind(Kind::TextNote).into();
let fixed_vec: Request = vec![Filter::new().kind(Kind::TextNote)].into();
let fixed_array: Request = [Filter::new().kind(Kind::TextNote)].into();
```

`Subscriptions::subscribe` and `Scoped::subscribe` (in `fava`) both take `impl Into<Request>`, so a
bare `Filter`, `Vec<Filter>` or filter array can be passed directly wherever a `Request` is
expected, as shown above. A `Request::live(filters)` wraps a `fava_live::Live<Vec<Filter>>` instead:
later changes to that `Live`'s value refilter the same observation and relay demand — never open a
second one — the same way a live request is described below. Both variants, `Request::Fixed(..)`
and `Request::Live(..)`, are public and directly constructible by name — `.into()`/`live(..)` are
convenience, not the only way to build one. `Request` and `Demand` are plain `Clone` data, and
`Subscriptions` (the constructor-level owner, distinct from one `Subscription`) is a cheap `Clone`
handle too, the same as `Events`/`Routing`.

## Subscribing, reading and the relay demand it creates

`subscribe` opens one `fava_events::Observation` for the request's filters, under the scope's
`cache`/`admitted_relays` policy, plus (when the scope enables relays and the filters are
non-empty) one relay `Req` per distinct relay URL that ends up wanted: every URL in
`scope.work_relays()`, plus — when the scope uses routers — every router-selected destination's
relay too. There is exactly one `Demand`/`Req` per URL, never one per source that named it: if both
`work_relays()` and a router destination name the same relay, that relay's one `Demand.filters` is
the union of every filter either source asked for there (each filter added once, duplicates
dropped), not two separate demands. The example below scopes with an explicit `exclusive_relays`
set, which both skips router discovery and is the scope's real relay work set; see `fava-scope`'s
own documentation for the full merge/resolution rules this crate just consumes.

`subscribe` is a plain synchronous function, but two separate things inside it can call
`tokio::spawn`, and either one needs an active Tokio runtime around the call: its own background
watcher task, spawned only when the request can change later (`Request::live(..)`) or the scope
uses routers (`uses_routers()`), to re-run `refresh` when that input changes; and, inside that same
initial `refresh`, `relay_for` itself — called for every relay URL the scope wants demand on —
which spawns via `Relay::new` (see `fava-relay`'s own documentation) whenever the URL/account key
hasn't been seen before.

Neither has to happen: a `Request::Fixed` subscription whose scope has `relays()` false, or whose
filters are empty, never enters the branch that calls `relay_for` at all, and never creates a route
either, so it spawns nothing and genuinely needs no runtime. Even when `relay_for` is called, it
only spawns on a cache miss — a key the registry already holds is just cloned, not recreated. These
are real, checkable conditions, not a blanket "always" or "never" — the ordinary, simple default is
still to call `subscribe` from within a Tokio runtime, since which of these cases applies depends on
the scope and the registry's current contents at that moment, not on the shape of `subscribe` alone.

```rust
use std::collections::BTreeSet;

# use std::collections::BTreeMap;
# use std::sync::{Arc, Mutex};
# use fava_event_model::EventRecord;
# use fava_events::Events;
# use fava_relay::{
#     BoxFuture, InboundFrame, OutboundFrame, RecordSink, Relay, Transport, TransportError,
#     TransportSession, TransportWriter,
# };
# use fava_routing::Routing;
# use nostr::prelude::{PublicKey, RelayUrl};
# use tokio::sync::{mpsc, oneshot};
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# impl Transport for TestTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
#             opened.await.map_err(|_| TransportError::new("connection refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }
# struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for TestWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
# }
# fn lazy_registry(transport: Arc<dyn Transport>, records: RecordSink) -> Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync> {
#     let relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>> = Mutex::new(BTreeMap::new());
#     Arc::new(move |url, account| {
#         relays.lock().unwrap().entry((url.clone(), account)).or_insert_with(|| Relay::new(url.clone(), Arc::clone(&transport), Arc::clone(&records))).clone()
#     })
# }
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};

# #[tokio::main]
# async fn main() {
let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
let transport = Arc::new(TestTransport { connects });
let events = Events::new(None);
let records: RecordSink = {
    let events = events.clone();
    Arc::new(move |record: EventRecord| events.update(record))
};
let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
let relay_for = lazy_registry(Arc::clone(&transport) as Arc<dyn Transport>, records);
let subscriptions = Subscriptions::new(events, Routing::new(), relay_for);

let scope = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
        ..Default::default()
    },
    ..Default::default()
});
let subscription = subscriptions.subscribe(Filter::new().kind(Kind::TextNote), scope);

// One relay demand was opened for the scope's one relay.
let demands = subscription.demands().snapshot();
assert_eq!(demands.len(), 1);
assert_eq!(demands[0].relay, relay_url);

// Answer the connection and observe the REQ actually reach the wire.
let session = awaiting_connection.recv().await.unwrap();
let (writes, mut outbound) = mpsc::unbounded_channel();
let (incoming, received) = mpsc::channel(1);
assert!(session
    .send(TransportSession {
        writer: Arc::new(TestWriter(writes)),
        incoming: received,
    })
    .is_ok());
let subscription_id = match outbound.recv().await.unwrap() {
    OutboundFrame::Req { subscription_id, filters } => {
        assert_eq!(filters, vec![Filter::new().kind(Kind::TextNote)]);
        subscription_id
    }
    frame => panic!("expected a REQ, got {frame:?}"),
};

// Deliver a matching event over that connection; `records()` picks it up.
let keys = Keys::generate();
let event: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
    .finalize(&keys)
    .unwrap();
let mut records_changes = subscription.records().changes();
incoming
    .send(Ok(InboundFrame::Event { subscription_id, event }))
    .await
    .unwrap();
records_changes.changed().await.unwrap();
assert_eq!(subscription.records().snapshot().len(), 1);
# }
```

## Live requests refilter the same subscription

A `Request::live` request's `Live<Vec<Filter>>` changing re-evaluates the observation's filters and
the relay demand in place: an existing demand whose filters didn't change is kept untouched: no
CLOSE/REQ round trip; one whose filters did change is replaced — the replacement `Req` is acquired
before the old one is dropped, so `demands()` itself never has a moment with no entry for that URL.
The two resulting outbound frames (the new REQ, the old CLOSE) can still reach the relay in either
order over the wire; this crate guarantees the object-level replace-before-drop, not a specific wire
arrival order. A relay no longer named by the new filters at all is released (its `Req` dropped,
sending CLOSE if the relay was connected) with no replacement.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::sync::{Arc, Mutex};
# use fava_event_model::EventRecord;
# use fava_events::Events;
# use fava_relay::{
#     BoxFuture, OutboundFrame, RecordSink, Relay, Transport, TransportError, TransportSession,
#     TransportWriter,
# };
# use fava_routing::Routing;
# use nostr::prelude::{PublicKey, RelayUrl};
# use tokio::sync::{mpsc, oneshot};
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# impl Transport for TestTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
#             opened.await.map_err(|_| TransportError::new("connection refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }
# struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for TestWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
# }
# fn lazy_registry(transport: Arc<dyn Transport>, records: RecordSink) -> Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync> {
#     let relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>> = Mutex::new(BTreeMap::new());
#     Arc::new(move |url, account| {
#         relays.lock().unwrap().entry((url.clone(), account)).or_insert_with(|| Relay::new(url.clone(), Arc::clone(&transport), Arc::clone(&records))).clone()
#     })
# }
use fava_live::Value;
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::{Request, Subscriptions};
use nostr::prelude::{Filter, Kind};

# #[tokio::main]
# async fn main() {
let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
let transport = Arc::new(TestTransport { connects });
let events = Events::new(None);
let records: RecordSink = {
    let events = events.clone();
    Arc::new(move |record: EventRecord| events.update(record))
};
let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
let relay_for = lazy_registry(Arc::clone(&transport) as Arc<dyn Transport>, records);
let subscriptions = Subscriptions::new(events, Routing::new(), relay_for);
let scope = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
        ..Default::default()
    },
    ..Default::default()
});

let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let subscription = subscriptions.subscribe(Request::live(filters.live()), scope);
let session = awaiting_connection.recv().await.unwrap();
let (writes, mut outbound) = mpsc::unbounded_channel();
let (_incoming, received) = mpsc::channel(1);
assert!(session
    .send(TransportSession { writer: Arc::new(TestWriter(writes)), incoming: received })
    .is_ok());
let first_subscription_id = match outbound.recv().await.unwrap() {
    OutboundFrame::Req { subscription_id, .. } => subscription_id,
    frame => panic!("expected a REQ, got {frame:?}"),
};

let mut demand_changes = subscription.demands().changes();
filters.set(vec![Filter::new().kind(Kind::Metadata)]).unwrap();
demand_changes.changed().await.unwrap();

// Both frames land, in either order over the wire.
let mut saw_new_req = false;
let mut saw_old_close = false;
for _ in 0..2 {
    match outbound.recv().await.unwrap() {
        OutboundFrame::Req { subscription_id, filters } => {
            assert_ne!(subscription_id, first_subscription_id);
            assert_eq!(filters, vec![Filter::new().kind(Kind::Metadata)]);
            saw_new_req = true;
        }
        OutboundFrame::Close { subscription_id } => {
            assert_eq!(subscription_id, first_subscription_id);
            saw_old_close = true;
        }
        frame => panic!("unexpected frame {frame:?}"),
    }
}
assert!(saw_new_req && saw_old_close);
assert_eq!(subscription.demands().snapshot().len(), 1);
# }
```

`relay_for` is only ever called for a URL that ends up with at least one filter wanted for it; it is
infallible and never asked to report "no relay" for a relay the scope does want. A subscription
ends up with zero `Demand`s — and `relay_for` is not called at all — in any of these cases: the
scope's `relays()` is `false`; the request's filters are empty; `work_relays()` is empty because an
explicit (empty) `exclusive_relays` set was given, which also turns routers off; or routers are in
use but the current route has not selected any destination yet. The last case is not final: once
routing does select a destination, the next refresh adds its `Demand` the same way a live request's
filters changing does (see "Live requests refilter the same subscription" below) — a subscription
that currently has zero demand is not the same as one that can never gain any.

## `Demand` and relay progress

```text
pub struct Demand {
    pub relay: RelayUrl,
    pub filters: Arc<[Filter]>,
    pub progress: Live<ReqProgress>,
}
```

`demand.progress` is the same `Live<fava_relay::ReqProgress>` the underlying `Req` exposes:
`ReqProgress { state: ReqState, eose: bool }`, where `ReqState` is `Pending` (not yet sent),
`Active` (sent and open), or `Closed(reason)`, and `eose` records whether the relay has signaled
end-of-stored-events — after which a held REQ keeps asking for newer matching events, so EOSE is
progress information only, never a signal to stop reading. `Subscription::demands()` (below)
replaces its whole snapshot *before* a displaced `Req` is dropped, so a consumer resampling
`demands()` never observes a relay disappear from the list without a replacement already in place
for it (when one was wanted).

## Reading a `Subscription`: records, occurrences, demands, and `current()`

```text
impl Subscription {
    fn records(&self) -> Live<Arc<[EventRecord]>>
    fn occurrences(&self) -> Occurrences
    fn demands(&self) -> Live<Arc<[Demand]>>
    fn current(&self) -> (Level<Arc<[EventRecord]>>, Arc<[Demand]>, Vec<(Live<ReqProgress>, Level<ReqProgress>)>)
}
```

`records()` and `demands()` are the same kind of `Live` view `fava-events` and `fava-relay` already
use; `occurrences()` drains ephemeral-kind matches once each, the same way `fava_events::Observation`
does. `Subscription` is **not** `Clone`; each of these three accessors, every time it is called,
retains the `Subscription`'s underlying registration on its own via an internal reference count —
so a caller can drop the `Subscription` value itself right after extracting a `Live`/`Occurrences`
from it, and the subscription (its observation and its relay demand) stays live for as long as that
extracted handle is held. See "Lifetime: what keeps a subscription alive" below.

`current()` captures records, the current demand list, and each demand's *frozen* progress level —
all from one single applied transition, while holding the same lock `subscribe`'s background
refresh takes to publish a new demand set. Reading `records()`, `demands()` and each demand's
`progress` as three separate calls can observe them at different transitions (e.g. a demand for a
relay whose `Req` was just displaced, mixed with records already reflecting the new filters); `current()`
cannot straddle a transition like that, which is the reason to prefer it when a consumer needs
records and demand state to agree with each other at one instant.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::sync::{Arc, Mutex};
# use fava_event_model::EventRecord;
# use fava_events::Events;
# use fava_relay::{
#     BoxFuture, RecordSink, Relay, Transport, TransportError, TransportSession, TransportWriter,
# };
# use fava_routing::Routing;
# use nostr::prelude::{PublicKey, RelayUrl};
# use tokio::sync::{mpsc, oneshot};
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# impl Transport for TestTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
#             opened.await.map_err(|_| TransportError::new("connection refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }
# struct TestWriter(mpsc::UnboundedSender<fava_relay::OutboundFrame>);
# impl TransportWriter for TestWriter {
#     fn write(&self, frame: fava_relay::OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
# }
# fn lazy_registry(transport: Arc<dyn Transport>, records: RecordSink) -> Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync> {
#     let relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>> = Mutex::new(BTreeMap::new());
#     Arc::new(move |url, account| {
#         relays.lock().unwrap().entry((url.clone(), account)).or_insert_with(|| Relay::new(url.clone(), Arc::clone(&transport), Arc::clone(&records))).clone()
#     })
# }
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{Filter, Kind};

# #[tokio::main]
# async fn main() {
let (connects, _awaiting_connection) = mpsc::unbounded_channel();
let transport = Arc::new(TestTransport { connects });
let events = Events::new(None);
let records: RecordSink = {
    let events = events.clone();
    Arc::new(move |record: EventRecord| events.update(record))
};
let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
let relay_for = lazy_registry(Arc::clone(&transport) as Arc<dyn Transport>, records);
let subscriptions = Subscriptions::new(events, Routing::new(), relay_for);
let scope = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url]))),
        ..Default::default()
    },
    ..Default::default()
});
let subscription = subscriptions.subscribe(Filter::new().kind(Kind::TextNote), scope);

let (records_level, demands, progress) = subscription.current();
assert!(records_level.value().is_empty());
assert_eq!(demands.len(), 1);
assert_eq!(progress.len(), 1);
// Each progress entry pairs a resample-able `Live` with the frozen level `current()` captured.
let (_live, frozen) = &progress[0];
assert_eq!(frozen.value(), demands[0].progress.level().value());
# }
```

## Draining ephemeral occurrences

```text
impl Occurrences {
    fn next(&self) -> Option<EventRecord>
    fn changes(&self) -> Changes
}
```

`Subscription::occurrences()` has the exact same contract as `fava_events::Observation::occurrences()`
(see that crate's README for the full semantics: once-each delivery, no `Iterator` impl, a shared
queue across every `Occurrences` handle taken from the same subscription, coalesced wakes that never
drop a queued arrival). The only thing this crate adds is that an `Occurrences` taken here also
retains the `Subscription`'s registration — including its relay demand — for as long as it is held,
the same as `records()` and `demands()` do.

## Lifetime: what keeps a subscription alive

`Subscription` has no `close()`/`stop()` method. A subscription's observation and relay demand stay
open exactly as long as at least one handle that retains them is alive: the `Subscription` value
itself, or any `Live`/`Occurrences` taken from `records()`, `demands()`, or `occurrences()`. Once
the *last* such handle drops, the subscription stops the same way an explicit stop would: its
background live-refresh task (if the request or route can change) is aborted, every held `Req` is
dropped (sending CLOSE to each relay that was connected), and the underlying `Events::Observation`
is closed. A `Live`/`Occurrences` taken before that point keeps returning its last value and
reports closure correctly afterward, the same as `fava-events`' own `Live`/`Occurrences` do.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::sync::{Arc, Mutex};
# use fava_event_model::EventRecord;
# use fava_events::Events;
# use fava_relay::{
#     BoxFuture, OutboundFrame, RecordSink, Relay, Transport, TransportError, TransportSession,
#     TransportWriter,
# };
# use fava_routing::Routing;
# use nostr::prelude::{PublicKey, RelayUrl};
# use tokio::sync::{mpsc, oneshot};
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# impl Transport for TestTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, opened) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
#             opened.await.map_err(|_| TransportError::new("connection refused"))
#         })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }
# struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for TestWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
# }
# fn lazy_registry(transport: Arc<dyn Transport>, records: RecordSink) -> Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync> {
#     let relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>> = Mutex::new(BTreeMap::new());
#     Arc::new(move |url, account| {
#         relays.lock().unwrap().entry((url.clone(), account)).or_insert_with(|| Relay::new(url.clone(), Arc::clone(&transport), Arc::clone(&records))).clone()
#     })
# }
use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{Filter, Kind};

# #[tokio::main]
# async fn main() {
let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
let transport = Arc::new(TestTransport { connects });
let events = Events::new(None);
let records: RecordSink = {
    let events = events.clone();
    Arc::new(move |record: EventRecord| events.update(record))
};
let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
let relay_for = lazy_registry(Arc::clone(&transport) as Arc<dyn Transport>, records);
let subscriptions = Subscriptions::new(events, Routing::new(), relay_for);
let scope = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some(BTreeSet::from([relay_url]))),
        ..Default::default()
    },
    ..Default::default()
});
let subscription = subscriptions.subscribe(Filter::new().kind(Kind::TextNote), scope);
let session = awaiting_connection.recv().await.unwrap();
let (writes, mut outbound) = mpsc::unbounded_channel();
let (_incoming, received) = mpsc::channel(1);
assert!(session
    .send(TransportSession { writer: Arc::new(TestWriter(writes)), incoming: received })
    .is_ok());
let subscription_id = match outbound.recv().await.unwrap() {
    OutboundFrame::Req { subscription_id, .. } => subscription_id,
    frame => panic!("expected a REQ, got {frame:?}"),
};

let records_live = subscription.records(); // retains the subscription on its own
drop(subscription); // the only other handle

// The retained `records_live` keeps the registration (and its relay demand) alive.
tokio::task::yield_now().await;
assert!(matches!(
    outbound.try_recv(),
    Err(tokio::sync::mpsc::error::TryRecvError::Empty)
));

drop(records_live); // now nothing retains the subscription
tokio::task::yield_now().await;
assert_eq!(outbound.recv().await.unwrap(), OutboundFrame::Close { subscription_id });
# }
```
