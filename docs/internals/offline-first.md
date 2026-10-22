# Offline-first

Being offline is an ordinary state for fava2, not a mode it switches into. This guide follows one
thread through the four mechanisms the [architecture overview](architecture-overview.md)
introduces — one scope, one event level, one record sink, one way to observe a value — to show
why that holds: how a read answers with no relay reachable, how a publish becomes a durable
intent before any network operation, what a reconnect resumes on its own, and what a restart
resumes instead. Read the architecture overview first if those four mechanisms are unfamiliar;
this guide assumes them and goes deeper only where offline behavior adds something new.

## 1. Reading without a relay

A read's relay work and a read's result are two different things. `Scope.sources.use_relays` decides
whether a `subscribe` opens any REQs at all; it has no effect on what that same read can already
see. With relay work off, or with every relay simply unreachable, a read still resolves against
the same combined selection the architecture overview describes (§3): direct accepted records —
your own accepted publications included, signed or not — plus whatever the app's optional cache
contributes, plus any other attached source.

```rust
let offline = fava.scoped(Scope {
    sources: Sources { use_relays: Some(false), ..Default::default() },
    ..Default::default()
});
let drafts = offline.subscribe(
    Filter::new().kind(Kind::TextNote).author(me),
    Arc::new(|change| match change {
        ObservationChange::AddedOrUpdated(event) => show_event(event),
        ObservationChange::Removed(id) => remove_event(id),
    }),
);
```

`query` takes the same scope and answers once, synchronously, with no REQ either:

```rust
let notes = offline.query(&[Filter::new().kind(Kind::TextNote).author(me)]);
```

The event cache is optional at every step of this. A cache that's
configured can still fail one particular read — its own disk access, a lock, whatever the
backend's reason — and that failure stays local to that read: the caller gets an ordinary result
built from everything else, the cache owner's own status counts the failure, and the next read
tries the cache again on its own terms. None of these conditions disables another source's
contribution:

| Situation | What's missing | What still answers |
|---|---|---|
| no cache configured at all | the cache's contribution, permanently, for every read | direct records, every other attached source |
| this read's cache turned off (`sources.cache = Some(false)`) | the cache's contribution, for this one read | the same cache answers a different read with `cache: true` |
| a configured cache's read failing | that call's cache records and facts; `read_facts: None` is failure, `Some(empty)` succeeds | ordinary records from the additional query still answer; a later call tries the cache again |
| no relay reachable | new relay-sourced records, new relay confirmation | everything already accepted — direct, cached, or relay-sourced from before the relay went unreachable, provenance included |

## 2. Publishing as durable intent

`publish` accepts an event and returns that publication's identity, a `PublicationId` — before
any network operation, and before a signature exists if none is available. The scope supplies the
account and the destinations; the call itself needs neither a reachable connection nor an
attached signer. Admission has exactly two ways to fail: the scope offers no delivery path at all
(`PublishError::NoDeliveryPath`), or the publication store's own write fails
(`PublishError::Store`). Nothing about a current account or a missing signer gates it. A `pubkey`
is always present on the event itself; what varies is who signs it — an unsigned event signs as
the scope's account if one is set, else its own `pubkey`, while an already-signed input keeps the
author it arrived with. A delivery path is a property of the scope, not of the network: the
default scope has one, because routers are free to look for destinations, whether or not any
relay actually answers right now. That's a different `use_relays` setting than §1's read, which
turned relay work off on purpose; a publish still names where it means to go even while nothing
is reachable.

```rust
let mut unsigned = EventBuilder::new(Kind::TextNote, "gm").finalize_unsigned(me);
unsigned.ensure_id();
let event = fava_event_model::Event {
    id: unsigned.id.expect("ensure_id sets it"),
    pubkey: unsigned.pubkey,
    created_at: unsigned.created_at,
    kind: unsigned.kind,
    tags: unsigned.tags,
    content: unsigned.content,
    sig: None,                                  // no signer needed to accept it
};
let record = EventRecord::new(Arc::new(event), BTreeMap::new());
let id = fava.default().publish(record)?;

let state = fava.default().publication(id).expect("just admitted");
state.event_record.event().sig;                  // still None, if no signer answered yet
state.targets;                                   // destinations so far
state.answers;                                   // relay -> Accepted{..} | Refused{..}, so far
```

`publication(id)` is a fresh read each time, not a handle that pushes updates — call it again to
see what changed. Signing proceeds independently of the call that admitted the record: fava-accounts
is asked for a signature and keeps waiting while no signer answers, with the event visible,
unsigned, in every matching read meanwhile. The same holds for destinations: they start from the
scope and grow as routing resolves, as many as there are and whenever each lookup finds one
(architecture overview §6). A destination is sent to as soon as it's committed and the event has
a signature, whether or not routing elsewhere has finished.

The committed record reaches fava-events through the same one shared sink a relay connection uses for
its own inbound events — fava's one ordered full-record drain (architecture overview §5, "One
sink, two producers"). A read becomes able to see it once that drain applies it through fava-events'
ordinary selection and admission; that hop is asynchronous, with no scheduling or latency
guarantee either way. A signature arriving
later, or a destination's answer landing, re-emits the same record the same way.

## 3. Reconnecting

A relay connection is retried automatically for as long as something holds it — a subscription's
demand, an unanswered send — and it is never given up on by the relay itself; giving up is the
holder releasing its demand. A fresh connection gets back everything that's still held on it: each
REQ is written again, unchanged, under its own subscription id, and every send still held is
written again too. `relay.connected()` is the one live value exposed for any of this — it reports
only whether a session is currently open, the same connection-state value the architecture
overview's "Observing a value" section lists (§4); it goes true as soon as the session opens, not
once the rewrite below has actually finished.

```
connection drops (held demand unchanged: the subscription, the unanswered send, are still there)
        │
        ▼
relay.connected() goes false
        │
   retries while held
        ▼
new session opens
        │
        ▼
relay.connected() goes true          — a session is open now; it does not say the rewrite below
                                        is done
        │
        ▼
every REQ still held is written again, under its own id
every send still held is written again
```

Authentication belongs to the connection that was challenged, not to whatever is waiting on it:
only a REQ or a send the relay actually refuses with an `auth-required:` message waits on
that challenge, with no deadline; anything else already open on the connection keeps running
unaffected. The design the architecture overview lays out (§6) has the connection build its AUTH
event, ask the app's policy which account (if any) should answer, sign through fava-accounts, and let
the relay's own answer settle it — on success, every open REQ and every waiting send on that
connection is written again; on failure, only what was waiting on that one challenge ends, with
the relay's message. A reconnect starts this over from the top: the connection has no memory of a
previous answer.

None of that challenge/policy/sign/answer flow exists in `fava-relay` yet — no AUTH frame
handling, no policy, nothing for it in the wire protocol (architecture overview §9). What's built
today is the reconnect-and-rewrite mechanism above.

## 4. Starting and restoring

Building `Fava` again — after a crash, a restart, or just the app choosing to shut down —
assembles fresh owners every time; `Fava` itself holds no state between runs. The app supplies a
required publication-store adapter and an optional cache adapter, re-adds its accounts and
signers, and reinstalls its routers; `FavaPublications` persists its durable intent — which record
exists, its destinations, its answers — through whichever store the app handed it (architecture
overview §8). Two things follow from that for offline-first specifically.

**Subscriptions are the app's to recreate.** fava2 holds no durable subscription of any kind —
closing the process ends every open read, and nothing reopens on the next `Fava::new`. An app that
wants the same read back issues the same `subscribe` call again. Its initial callback deliveries already
contains the cache and whatever direct records — restored publications included — the drain has
applied by then (§1); nothing guarantees that moment either way, so a record the drain hasn't
reached yet simply arrives through an ordinary update instead.

**A publication resumes from what its store actually saved**, not from what might really have
happened on a relay in the meantime. `FavaPublications` loads every retained record and enqueues each
one on the shared sink, in order, before starting any of their resumed signing, routing or sends —
so a later signature or route update can't get ahead of a still-queued restored record. What
resumes after that is only the work still outstanding by the saved record's own account: a missing
signature is asked for again, unfinished routing keeps discovering, and a send goes again to any
destination with no saved answer. That last part is not the same as "any destination that never
really got a reply": if a relay answered `OK` true and the process crashed before that answer was
written to the store, the saved record still shows that destination unanswered, and restart sends
to it again. Whatever the store actually has on disk is the only thing that decides what resumes.

Past that one ordering fact — enqueued before resumed work begins — nothing else here has a fixed
sequence: the drain applying a queued record, the app getting around to recreating a subscription,
and resumed work producing its own further updates all proceed independently.

```
process restarts, two publications still outstanding
        │
        ▼
fava-publications loads both saved records
        │   one had reached Accepted on relay1 — but the process crashed before that
        │   answer was written, so the saved record still shows relay1 unanswered
        ▼
both records enqueued on the shared sink, in order, before either one's resumed work begins
        │
        ├───────────────────┬────────────────────────┐
        ▼                   ▼                        ▼
  the drain applies    Fava::new returns;      outstanding work resumes: the missing
  each record through  the app recreates its    signature is asked for again, unfinished
  fava-events' ordinary      subscriptions            routes keep discovering, relay1 is sent
  selection, as in §2   whenever it does         to again
        │                   │                        │
        └───────────────────┴────────────────────────┘
                             │
                             ▼
     a recreated read's current records update the ordinary way (§2) as the drain
     catches up — not a guaranteed initial snapshot, just the same live update any
     read gets
```

Whether a crash loses the cache's or the publication store's very last write is each adapter's
own backend-specific durability question, not fava2's.
