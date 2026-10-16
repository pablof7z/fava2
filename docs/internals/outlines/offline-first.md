# Offline-first — section plan

Plans `docs/internals/offline-first.md`. For each section: what it teaches, and the
illustrations it uses. Source/authority notes live separately, outside the repository.

**Teaches:** that offline is an ordinary state cross-crate, not a mode — what keeps working
without a relay, how a publish becomes durable intent before any network operation, and what a
reconnect and a restart each resume without being told to.
**Depth:** the behavior an app sees crossing Events, Publications, Relays, Routing and
Authentication. No single crate's storage schema or wire framing.
**Not covered:** ground [the architecture overview](../architecture-overview.md) already
teaches (the owners, a scope, the one event level, observing a value) — referenced, not
repeated. Status beyond the final section.

**Opening.** Nothing below is special-cased for being offline: every mechanism already has to
work with a relay absent, slow, or mid-reconnect. Three things an app can rely on while offline:
reading what the cache and its own unsent work already hold, publishing and seeing the result at
once, and reconnecting resuming on its own.

---

## 1. Reading without a relay

Teaches Events' combined selection answering the same way with zero relays reachable: direct
retained records and the cache are sources like any other; cache-off removes only the calling
read's own cache contribution, never writes or another source; a failed cache read is that one
caller's empty candidate/support set, not an error any other reader sees. Exclusive admission
(an intended or an actually observed relay) applies the same whether or not a relay is reachable.

- Trace: `subscribe` with relay work off — cache snapshot plus direct retained records, no REQ,
  no router consulted — reaching the same combined selection §3 of the architecture overview
  describes.
- Table: three ways a read can come back empty (cache turned off, cache unreachable, no relay
  reachable) against what each one actually removes.

## 2. Publishing as durable intent

Teaches `publish` committing before any network operation: no signer, connection or route is
needed to get a `Publication` handle back. The retained record — unsigned included — is visible
at once in every open observation whose filters match it. Signing waits without blocking
admission or exposing a signing state of its own; an app reads signer availability from Accounts,
not from the publication. Destinations start from the scope and grow as routers resolve, queued
the same way whether or not anything is reachable yet.

- Worked scenario: offline, publish a note p-tagging three accounts — one relay list already
  cached, two not. Admitted and visible unsigned at once; destinations grow across two passes as
  the outbox router's lookups resolve, one relay at a time.
- Illustration: a scoped publish call and reading the returned handle's event, destinations and
  answers before any of them have a result yet.
- Table: no signer attached / signer attached but unavailable / signer available — the same
  waiting path and the same shown placeholder, until Accounts answers.

## 3. Reconnecting

Teaches a relay connection as something retried automatically while held, not re-established on
request: a dropped connection backs off and retries; a fresh connection gets every subscription
it held written again unchanged, and every unsettled send written again. Authentication belongs
to the connection, not to what is waiting on it — a reconnect starts it over, and once it
succeeds, every subscription and waiting send on that connection is written again. Routing keeps
adding destinations as routers resolve, independent of any one relay's connection state.

- Timeline figure: connection drops → backoff retries → reconnects → held subscriptions rewritten
  → authentication challenge answered → waiting sends flush.
- Table: what a reconnect restores on its own (subscription filters, pending sends,
  authentication) against what only a restart restores instead (§4).

## 4. Starting and restoring

Teaches that fava2 persists nothing of its own: the event cache and the publication store are
both supplied by the app at construction. Restart resumes only unfinished work — a missing
signature is asked for again, unfinished routing is asked for again, an event is sent again only
to a destination that never answered — while a settled destination is not resent. Publications
re-emits every retained record ahead of the relay drain, so reads see restored publications
immediately rather than after whatever relay traffic arrives first. A crash can still lose the
most recent writes to either store: the event cache is a rebuildable cache, and a publication
write that never reached its store is simply gone.

- Trace: a process restarts with two unsettled publications and one previously open subscription
  — load, re-emit, resume signing/routing/sends, subscription reopens independently of any of it.
- Short list: what the two app-supplied stores guarantee on restart, and what they don't
  (physical durability is the backend's contract, not fava2's).

## 5. Implementation status

Teaches the difference between settled-but-unbuilt and undecided for this topic, in two short
lists: the signing-side gaps that bear on publishing while offline (one asynchronous signing
door, a real signing failure reaching the app), and what's still open about how directly Events
may know about and coordinate with the cache.
