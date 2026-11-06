# Offline-first

Being offline is an ordinary state for fava2, not a mode it switches into. This guide follows one
thread through the four mechanisms the [architecture overview](architecture-overview.md)
introduces — one scope, one event level, one record sink, one way to observe a value — to show
why that holds: how a read answers with no relay reachable, how a publish becomes a durable
intent before any network operation, what a reconnect resumes on its own, and what a restart
resumes instead. Read the architecture overview first if those four mechanisms are unfamiliar;
this guide assumes them and goes deeper only where offline behavior adds something new.

## 1. Reading without a relay

A read's relay work and a read's result are two different things. `use_relays(false)` on a
`subscribe` decides whether it opens any REQs at all; it has no effect on what that same read can
already see. With relay work off, or with every relay simply unreachable, a read still resolves against
the cache, which holds every unfinished publication published in this process, signed or
unsigned (a persistent cache also holds those restored at startup). Open observations hold event
IDs, not events: an event the cache evicted stays with the app that holds it, and a filter change
keeps it only while some holder still has it.

```rust
let drafts = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(me))
    .use_relays(false)
    .on_change(|change| {
        for event in change.added_or_updated {
            show_event(event);
        }
        for id in change.removed {
            remove_event(id);
        }
    })
    .start();
```

`query` answers once, synchronously, with no REQ either, newest first:

```rust
let notes = fava.query(Filter::new().kinds(KIND_TEXT_NOTE).authors(me)).get();
```

To try it, the REPL's `Network` switches the whole network off: `$net.offline()` closes every
connection and fails every new one until `$net.online()`
([`examples/fava-repl/modules/network`](../../examples/fava-repl/modules/network/README.md)). The
[`offline-first`](../../examples/fava-repl/showcase/offline-first/README.md) showcase runs this
section and the next as a script.

The app supplies one event cache. Its physical reads can fail: cache status counts the failure
and a later read tries again.

| Situation | What's missing | What still answers |
|---|---|---|
| cache record query fails | matching stored records | nothing for that call; open observations keep their held IDs, and a filter change during the failure keeps only events some holder still has |
| a targeted cache metadata read fails | that query's whole result | nothing for that call; open observations keep their held IDs, and a filter change during the failure keeps only events some holder still has |
| no relay reachable | new relay-sourced records, new relay confirmation | everything already accepted — direct, cached, or relay-sourced from before the relay went unreachable, provenance included |

## 2. Publishing as durable intent

`publish(..).start()` accepts an event and returns that publication's identity, a `PublicationId`
— before any network operation, and before a signature exists if the signer has not answered yet.
The session supplies the account and the signer, and the call itself needs no reachable
connection. Admission fails in four ways: the session offers no delivery path at all
(`PublishError::NoDeliveryPath`), the event is unsigned and nobody is logged in with a signer
(`PublishError::NoSigner`) or the signer is not its author (`PublishError::SignerMismatch`), a
builder has no kind (`PublishError::Build`), or the publication store's own write fails
(`PublishError::Store`). A signed event needs no signer. An unsigned one needs an attached signer,
which may be slow or unable to answer right now: the signature is then asked for, and waits. A
finalized event already fixes its `pubkey` and ID; builders resolve their author before
finalization. A delivery path is a property of the session's settings, not of the network: the
default has one, because routers are free to look for destinations, whether or not any relay
actually answers right now. That's a different `use_relays` setting than §1's read, which turned
relay work off on purpose; a publish still names where it means to go even while nothing is
reachable.

```rust
let event = fava_event_builder::EventBuilder::new()
    .kind(KIND_TEXT_NOTE)
    .set_content("gm")
    .finalize(me)?; // sig is None; the logged-in signer for `me` is asked to sign it
let id = fava.publish(event).start()?;

let state = fava.publication(id).expect("just admitted").snapshot();
state.record.event.sig;                          // still None, if no signer answered yet
state.record.targets;                            // destinations so far
state.record.answers;                            // relay -> Accepted{..} | Refused{..}, so far
```

`publication(id)` is a `Live<PublicationState>`: `snapshot()` reads the current state, and waiting
on the `Live` wakes when it changes. Signing proceeds independently of the call that admitted the
record: the author's signer is asked for a signature and keeps the request pending while it cannot
answer, with the event visible,
unsigned, in every matching read that names no relay meanwhile (a read limited to named relays
shows it once one of them accepts it). The same holds for destinations: they start from the
scope and grow as routing resolves, as many as there are and whenever each lookup finds one
(architecture overview §6). A destination is sent to as soon as it's committed and the event has
a signature, whether or not routing elsewhere has finished.

New publication records and later signature or relay-answer updates enter fava-events through
its ordinary nonblocking event callback. Its worker interprets each arrival and delivers
resolved changes to observations. A fresh query reads the published event from the cache once the
worker has processed it; returning from `publish` does not mean an observation has consumed its
queued change.

## 3. Reconnecting

A relay connection is retried automatically for as long as something holds it — a subscription's
demand, an unanswered send — and it is never given up on by the relay itself; giving up is the
holder releasing its demand. A fresh connection gets back everything that's still held on it: each
REQ is written again, unchanged, under its own subscription id, and every send still held is
written again too. `relay.connection()` is the one live value exposed for any of this — its `Connected`
state reports only that a session is currently open, the same connection-state value the architecture
overview's "Observing a value" section lists (§4); it goes true as soon as the session opens, not
once the rewrite below has actually finished.

The wait between attempts is 200 ms after the first failure, doubling after each failed attempt to
a cap of 5 minutes, so a long outage can leave a relay minutes from its next try once the network
is back. In the REPL, `$net.offline()` and `$net.online()` reproduce this
(see [§1](#1-reading-without-a-relay)).

```
connection drops (held demand unchanged: the subscription, the unanswered send, are still there)
        │
        ▼
relay.connection() leaves Connected
        │
   retries while held
        ▼
new session opens
        │
        ▼
relay.connection() is Connected      — a session is open now; it does not say the rewrite below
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
event, ask the app's policy which account (if any) should answer, sign with the signer the policy returns, and let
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
required publication-store adapter and event cache, re-adds its accounts and
signers, and reinstalls its routers; `FavaPublications` persists its durable intent — which record
exists, its destinations, its answers — through whichever store the app handed it (architecture
overview §8). Two things follow from that for offline-first specifically.

**Subscriptions are the app's to recreate.** fava2 holds no durable subscription of any kind —
closing the process ends every open read, and nothing reopens on the next `Fava::new`. An app that
wants the same read back issues the same `subscribe` call again. Its initial callback deliveries
come from fava-events' query over the cache. Restored publications are not replayed as arrivals:
a persistent cache already holds their events, while a memory cache shows them again only when
delivery re-emits them.

**A publication resumes from what its store actually saved**, not from what might really have
happened on a relay in the meantime. `FavaPublications` loads every retained record silently before
resuming delivery. What resumes is only the work still outstanding by the saved record's own account: a missing
signature is asked for again, unfinished routing keeps discovering, and a send goes again to any
destination with no saved answer. That last part is not the same as "any destination that never
really got a reply": if a relay answered `OK` true and the process crashed before that answer was
written to the store, the saved record still shows that destination unanswered, and restart sends
to it again. Whatever the store actually has on disk is the only thing that decides what resumes.

Recreating a subscription and resumed work producing further updates proceed independently.
Later signing, destination and answer changes enter the ordinary fava-events handoff.

```
process restarts, two publications still outstanding
        │
        ▼
fava-publications loads both saved records
        │   one had reached Accepted on relay1 — but the process crashed before that
        │   answer was written, so the saved record still shows relay1 unanswered
        ▼
saved records become queryable; outstanding work resumes
        │
        ├──────────────────────────────┐
        ▼                              ▼
  the app recreates its          the missing signature is asked for again,
  subscriptions; backfill        unfinished routes keep discovering,
  queries saved publications     relay1 is sent to again
                                       │
                                       ▼
                         later changes reach open reads through
                         the ordinary event callback
```

Whether a crash loses the cache's or the publication store's very last write is each adapter's
own backend-specific durability question, not fava2's.
