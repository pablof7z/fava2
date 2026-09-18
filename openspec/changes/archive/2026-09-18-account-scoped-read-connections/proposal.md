## Why

Pablo decided that simultaneous scoped reads must be wire-safe: each
`(relay URL, required account)` pair gets its own read connection, the same
pair may share one, and `None`, Alice, and Bob are incompatible connection
identities. AUTH for a required account may be declined, but a declined or
unsignable required AUTH must end that read work rather than authenticate as
someone else.

`RelayPool::relay_for` and `Relay::requiring_account` implement most of this:
the pool keys relays by `(RelayUrl, Option<PublicKey>)`, and
`fava-subscriptions` threads `SubscribeOptions::account` into `relay_for` for
every REQ it opens. But `fava-relay/src/relay.rs` does not fully hold the
no-substitution promise, because `Relay::send` is a generic per-author
operation on the same `Relay` object that also carries the required-account
constraint for reads:

- `auth_wanted` (`crates/fava-relay/src/relay.rs:1454`-`1482`) picks the main
  connection's AUTH identity as `sender.or_else(|| reads.then_some(self.required_account).flatten())`
  (line 1472): a pending, not-yet-declined send's author wins over the
  relay's own required account whenever one is queued. That sender choice is
  not gated on reads, so it also provides ordinary send-only AUTH. A relay built with
  `.requiring_account(bob)` that also has a pending send from Carol on its
  main connection (the ordinary, unscoped path every `send()` call defaults
  to — `add_send` always queues onto `Conn::Main`) will authenticate its main
  connection as Carol, not Bob, the first time it is challenged while Carol's
  send is outstanding.

`on_ok`'s AUTH-reuse check (`crates/fava-relay/src/relay.rs:1763`-`1767`) does
not need a matching fix: `run_session`
(`crates/fava-relay/src/relay.rs:1930`-`1993`) processes one inbound frame per
iteration and, immediately after any frame that sets `current.challenge`,
calls `auth_wanted` again before the next inbound frame can be read. Once the
`auth_wanted` fix below lands, `auth_wanted` for a required-account main
connection resolves to that account regardless of `reads`, so
`current.auth` leaves `Auth::None` for `Conn::Main` in the same synchronous
step that sets the challenge — `on_ok`'s `main_auth == 0` branch is never
reached with a challenge already present for a required-account relay. By the
time any send on that connection is actually refused with `OK false
auth-required:`, `main_auth` is already `1` or `2`, where the existing checks
(`main_required == Some(author)`, then `main_account != Some(author)`) already
route a non-matching author to their own connection correctly. This is
existing, correct behavior, not a gap to fix.

Once the wrong identity is chosen, `authenticate`'s guard
(`chosen account is not the event's author`, line 798) does not catch it: it
only compares the signed account against whatever `required` was already
computed, and by then `required` is already Carol. Bob's REQs and counts,
which only need *some* authenticated main connection to be resumed
(`resume_waiting` does not check whose account authenticated), proceed behind
an authentication that was never Bob's.

This is a real defect in the mechanism the canonical `relay-access` spec is
being asked to document, not a documentation-only gap. Fixing it is in scope
for this change, alongside recording connection identity and the
no-substitution contract in `relay-access` and adding the missing tests.

## What Changes

- Fix `auth_wanted`'s main arm exactly to
  `Conn::Main => self.required_account.or(sender)`. A relay with a required
  account therefore authenticates its main connection as that account, never
  as an incompatible pending sender. With no required account, the existing
  sender choice remains, including ordinary send-only AUTH. No change to
  `on_ok`: its reuse check already
  routes a non-matching author to their own connection correctly once that
  author's send is actually refused (see Why).
- Document connection identity as part of the requirements `relay-access`
  already states for `Relay`/`RelayPool` identity and pooling, rather than as
  a bolt-on: `(RelayUrl, Option<PublicKey>)` identity is folded into the
  existing "Connection use is the demand for a relay" and "Relay pooling and
  relay execution stay separate" requirements as MODIFIED deltas, preserving
  every scenario already there. The no-substitution AUTH contract stays a
  separate ADDED requirement, since it is a distinct rule (what a connection
  authenticates as) from connection identity and lifecycle (which connection
  a caller gets and when it is demanded).
- Add tests that make the contract durable:
  - a `fava-relay` regression test proving the sender-first defect above is
    fixed: Carol's EVENT is first written on Main; after a challenge, Main
    sends Bob's AUTH; after Bob's successful AUTH, the resumed REQ is written
    again on Main and no author connection has been requested at that actor
    checkpoint. Only after Carol's `OK false auth-required:` is injected is
    Carol's EVENT resent on `Author(carol)`, without another Main write after
    that refusal;
  - a `fava-relay` unit test proving that when an authentication policy for a
    required-account connection resolves to a different account, the relay
    sends no AUTH frame at all for that attempt, and only the refused waiting
    read fails with the relay's message while an independently open read
    remains usable;
  - a `fava-relay` unit test for the unsignable case: the policy names the
    required account but the signer cannot produce that account's AUTH event,
    and only the refused waiting read ends the same way a decline ends it
    while an independently open read remains usable;
  - one `fava-relay` test where a COUNT (not only a REQ) is waiting on the
    required-account connection, so "REQs and counts" in the spec text is not
    an untested claim about counts;
  - a `fava-relay` unit test proving a REQ that has not been refused with an
    `auth-required:` message on a required-account connection stays open and
    keeps receiving events when that connection's AUTH is declined or fails
    for a different waiting operation, so "a challenge... does not end open
    reads" is not an untested claim;
  - a `fava-subscriptions` integration test, driven over the real channel
    transport (`network`/`ChannelTransport`/`connect`/`written` from
    `crates/fava-subscriptions/tests/stream.rs`), proving that two
    subscriptions requiring different accounts (including `None` vs. an
    account) on the same relay URL open two separate wire connections, and
    that two subscriptions requiring the same account on one URL, using
    distinct filters that do not merge, produce both distinct REQ frames on
    the first connection.
- Production code change, scoped narrowly: the `auth_wanted` fix in
  `crates/fava-relay/src/relay.rs` described above. No change to `on_ok`,
  `RelayPool::relay_for`'s keying, `SubscribeOptions`, or any app-facing API.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `relay-access`: fold `(URL, required account)` connection identity into
  "Connection use is the demand for a relay" and "Relay pooling and relay
  execution stay separate" (MODIFIED), and add the requirement that a
  connection requiring one account never authenticates, and never ends its
  wait, as a different account (ADDED).

## Impact

- Code: `crates/fava-relay/src/relay.rs` — `auth_wanted`'s main-connection
  identity choice only. `on_ok` is unchanged.
- Spec: `openspec/specs/relay-access/spec.md` gains MODIFIED text for two
  existing requirements and one ADDED requirement via this change's delta.
- Tests: `crates/fava-relay/src/tests.rs` (new unit tests for the
  substitution-attempt guard, the sender-first regression, the unsignable
  case, the count-waiting case, and the unrefused-REQ-stays-open case) and
  `crates/fava-subscriptions/tests/stream.rs` (new integration test for
  wire-level connection separation and sharing).
- Docs: the stale `auth_wanted` doc comment in `crates/fava-relay/src/relay.rs`,
  the top of `crates/fava-relay/README.md`, `crates/fava-relay-pools/README.md`,
  `docs/architecture/authentication.md`, `docs/architecture/relays.md`,
  `docs/architecture/README.md`, `docs/architecture/resource-demand.md`,
  `docs/architecture/API.md`, `docs/architecture/publications.md`, `SPEC.md`, and
  this canonical spec's own
  Purpose statement (which currently says holding a handle is the demand,
  contradicting the "Connection use is the demand for a relay" requirement)
  each need updates once the fix lands; tracked as tasks in tasks.md, not
  edited by this artifact pass.
- No app-facing API, no new connection controls, no changes to
  `crates/fava-relay-pools`'s construction signature, `crates/fava-scope`, or
  `crates/fava`.
- Archive gate: this change must not archive until the asymmetric sibling
  retirement evidence in design.md is complete: the deleted
  `relay-state-without-demand` delta is explicitly superseded without syncing
  its stale text, and every `separate-relay-event-ownership` delta body and
  scenario is already canonical before its owner-approved `--skip-specs`
  archive. Any retained sibling text that changes canonical requires this
  delta to be refreshed before implementation or archival.
