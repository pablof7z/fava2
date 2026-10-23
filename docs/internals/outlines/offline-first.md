# Offline-first — section plan

Historical section plan from before the current event and signing contracts. The
[published guide](../offline-first.md) records the reconciled behavior.

Plans `docs/internals/offline-first.md`. For each section: what it teaches, and the
illustrations it uses. Source/authority notes live separately, outside the repository.

**Teaches:** that offline is an ordinary state cross-crate, not a mode — what keeps working
without a relay, how a publish becomes durable intent before any network operation, and what a
reconnect and a restart each resume without being told to.
**Depth:** the behavior an app sees crossing fava-events, fava-publications, Relays, fava-routing and
Authentication. No single crate's storage schema or wire framing.
**Not covered:** ground [the architecture overview](../architecture-overview.md) already
teaches (the owners, a scope, the one event level, observing a value) — referenced, not
repeated. Status beyond the final section.

**Opening.** Nothing below is special-cased for being offline: every mechanism already has to
work with a relay absent, slow, or mid-reconnect. Three things an app can rely on while offline:
reading what the cache and its own unsent work already hold; publishing, which only ever needs a
permitted delivery path and a successful local save, never a reachable connection or an attached
signer; and reconnecting resuming on its own.

---

## 1. Reading without a relay

Teaches fava-events' combined selection answering the same way with zero relays reachable: direct
retained records and an optional cache — supplied or not, by the app — are sources like any
other; cache-off removes only the calling read's own cache contribution, never writes or another
source; a failed cache read is that one caller's empty candidate/support set, not an error any
other reader sees. Exclusive admission (an intended or an actually observed relay) applies the
same whether or not a relay is reachable.

- Trace: `subscribe` with relay work off — cache snapshot plus direct retained records, no REQ,
  no router consulted — reaching the same combined selection §3 of the architecture overview
  describes.
- Table: four ways a read can come back empty — no cache configured at all, this read's cache
  turned off, a configured cache's read failing, no relay reachable — each removing only its own
  contribution, never another source's.

## 2. Publishing as durable intent

Teaches `publish` committing before any network operation, with exactly two real admission
failures — no permitted delivery path, or the initial store write failing — and nothing about a
current account or an attached signer gating it: an unsigned event's author resolves from the
scope's account, else the event's own pubkey. The committed record then reaches fava-events
through fava's one ordered full-record drain, the same queue relay-sourced records use, so a read
sees it once that drain delivers it, not necessarily the instant `publish` returns. Signing waits
with an absent signature and exposes no state of its own on the publication; an app reads signer
availability from fava-accounts. Destinations start from the scope and grow as routers resolve, queued
the same way whether or not anything is reachable yet.

- Worked scenario: offline, publish a note p-tagging three accounts — one relay list already
  cached, two not. Admitted and committed to the drain at once; destinations grow as each
  account's relay-list lookup resolves, not a fixed number of passes or one relay at a time.
- Illustration: `scoped.publish(record)` taking a ready `EventRecord` and returning a
  `PublicationId`; `scoped.publication(id)` reading back the current snapshot — its targets, its
  answers so far, whether routing has finished — a fresh read each time, not an owned reactive
  handle.

## 3. Reconnecting

Teaches a relay connection as something retried automatically while held, not re-established on
request: a dropped connection backs off and retries; a fresh connection gets every subscription
it held written again unchanged, and every send still held written again. The design gives
authentication to the connection itself, not to what is waiting on it — a reconnect would start
it over, and success would write every held subscription and send again — but no part of
that challenge/sign/answer flow exists in code yet, and nothing exposes an authentication status
either. fava-routing keeps adding destinations as routers resolve, independent of any one relay's
connection state.

- Timeline figure: connection drops → backoff retries → reconnects → held subscriptions
  rewritten, with the designed-but-unbuilt authentication step marked as such.
- Table: what a reconnect restores on its own today (subscription filters, pending sends)
  against what only a restart restores instead (§4).

## 4. Starting and restoring

Teaches that fava2 persists nothing of its own: the publication store is required at
construction, the event cache is optional. Restart resumes exactly the unfinished work its saved
progress shows — a missing signature is asked for again, unfinished routing is asked for again,
and an event is sent again to any destination with no saved answer, even one a relay already
accepted before the crash, since an answer that was never saved does not count as settled; there
is no retry policy or exactly-once guarantee beyond what was actually saved. Every restored
record is placed on the same drain a new publish or a relay-sourced record uses, before resumed
signing/routing/sends produce anything further — not a separate channel ahead of relay traffic,
and not a guarantee of immediate visibility (§2). The app recreates its own subscriptions on
startup; fava2 does not persist or reopen any subscription itself. A crash can still lose
whatever a store's last write never durably committed: the event cache is a rebuildable cache,
and an unsaved publication write simply does not resume.

- Trace: a process restarts with two unsettled publications — one already accepted by a relay
  whose answer was never saved — and an app that recreates its one subscription afresh: load,
  re-emit to the drain, resume signing/routing/sends, the recreated read finds what's already
  there.
- Short list: what the two app-supplied stores guarantee on restart, and what they don't
  (physical durability is the backend's contract, not fava2's).

## 5. Implementation status

Teaches the difference between settled-but-unbuilt and undecided for this topic, in two short
lists. Settled but not yet built: one asynchronous app-facing signing door, relay
authentication's whole same-connection design, and a reactive destination/answer handle on a
publication — today `publication(id)` is a one-shot snapshot read. Undecided: the interface a
real signing failure uses to reach the app at all.
