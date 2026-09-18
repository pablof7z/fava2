## Context

See proposal.md - Why for the full trace. Summary of what exists today:

- `crates/fava-relay-pools/src/lib.rs` keys its `relays: BTreeMap<(RelayUrl,
  Option<PublicKey>), Relay>` by URL and required account, and
  `required_accounts_have_distinct_stable_relay_identities` proves `None`/
  Alice/Bob get distinct stable relays while a repeated `(url, account)` pair
  shares one — but that test never opens a wire connection.
- `crates/fava-relay/src/relay.rs` (`requiring_account`, `authenticate`,
  `auth_wanted`, `auth_result`) is meant to reject any AUTH decision naming an
  account other than the one required and route that rejection through the
  same failure path as an outright decline. It does this correctly once a
  challenge's `required` argument is correct. But the `required` argument
  itself can be wrong: `auth_wanted`'s main-connection branch
  (`sender.or_else(|| reads.then_some(self.required_account).flatten())`,
  line 1472) lets a pending, undeclined send's author pre-empt the relay's own
  `required_account`. This is the one fix needed for the no-substitution
  contract to hold for a relay that both requires an account for reads and
  carries an ordinary send. `on_ok`'s reuse check (line 1763-1767) does not
  need a matching fix — see Decision 3.
- `crates/fava-subscriptions/src/lib.rs` passes `core.options.account` into
  `network.relays.relay_for(relay.clone(), core.options.account)` for every
  REQ it opens (line ~2034), and `subscription_context_participates_in_sharing`
  proves different `account` values produce different subscription cores —
  but that test never asserts anything about the underlying wire connection
  count.

This is a documentation-and-test change with one narrowly scoped production
fix, not a build of new mechanism.

## Goals / Non-Goals

**Goals:**
- Fix the sender-first AUTH identity defect in `fava-relay/src/relay.rs` so a
  required-account relay's main connection never authenticates as an
  incompatible sender.
- Fold `(URL, required account)` connection identity into the `relay-access`
  requirements that already own `Relay`/`RelayPool` identity and pooling,
  as MODIFIED deltas, and add the no-substitution AUTH contract as a
  separate ADDED requirement.
- Close the concrete, currently-unproven paths: the sender-first defect
  itself, an AUTH policy attempting to substitute a different account, the
  unsignable-required-account case, a count waiting on a required-account
  connection, and wire-level connection separation and sharing for
  concurrent scoped reads.
- Leave a safe, explicit archive order given two active sibling changes hold
  deltas for the same two `relay-access` requirements this change modifies.

**Non-Goals:**
- Redesigning `RelayPool`, `Relay`, or `SubscribeOptions` — their shape
  already matches the decision; only `auth_wanted`'s internal identity
  selection changes. `on_ok` is unchanged (see Decision 3).
- Any app-facing API, new connection control, or new Scope field.
- Touching `fava-scope` or `fava`'s account resolution — that plumbing
  already exists and is untouched.
- Editing `relay-state-without-demand` or `separate-relay-event-ownership`.
  Both are named below as active overlaps; this change coordinates around
  them by archive order, not by modifying their files.

## Decisions

### 1. MODIFIED, not ADDED, for the two requirements connection identity touches
Canonical `relay-access` already states, in "Connection use is the demand for
a relay," that "the relay pool SHALL return one stable `Relay` for a relay
URL" and, in "Relay pooling and relay execution stay separate," that the pool
"SHALL retain one stable relay for each URL it has returned." Both sentences
are about to become false as written: identity is `(URL, required account)`,
not URL alone, and two requests for the same URL with different required
accounts must NOT receive the same relay. Stating the account dimension as a
separate ADDED requirement would leave the URL-only sentences in place and
wrong. This change supplies complete MODIFIED versions of both requirements:
every existing scenario name and guarantee is preserved (URL-sharing, non-demand,
explicit connection, construction-operation, observation-survives-release,
shutdown), and the identity language changes consistently from "a relay URL"
/ "each URL" to "a relay URL and required read-authentication account
together" / "each `(URL, required account)` pair," with three added
scenarios (same-account sharing, no-account-vs-account distinctness,
different-accounts distinctness) carried over from what would otherwise have
been a third, redundant ADDED requirement.

The no-substitution AUTH contract (a relay never authenticates as a
different account than its required account) stays a separate ADDED
requirement: it is not about which relay a caller receives or when its
connection is demanded, but about what an already-identified connection is
allowed to send. Keeping it separate keeps each requirement independently
readable and testable.

**The construction operation itself stays URL-only.** `RelayPool::new` takes
`impl Fn(RelayUrl) -> Relay`, and `try_relay_for` calls `(self.create)(url)`
— never passing `account` into the closure — then applies
`.requiring_account(account)` to the returned `Relay` before inserting it
into `state.relays` under the `(url, account)` key
(`crates/fava-relay-pools/src/lib.rs:56`-`70`). The pool owns `(URL, required
account)` *membership*; the construction closure it calls stays exactly as
narrow as it is today. The "Relay pooling and relay execution stay separate"
MODIFIED requirement's "construction operation" scenario text must say the
pool supplies only the URL to that operation and applies the required
account to the result — not that the construction operation itself receives
the account. This is a wording correction to this change's own delta (see
spec.md), not a change to any code or API.

### 2. Sibling retirement is an archive gate
`separate-relay-event-ownership` and the now-deleted
`relay-state-without-demand` overlap the lifecycle/ownership requirements
modified here. Their retirement is deliberately asymmetric. Before
`account-scoped-read-connections` may be archived, evidence must show all of
the following:

1. The `relay-state-without-demand` owner explicitly acknowledges that its
   MODIFIED `relay-access` delta is superseded. Do **not** sync that stale
   delta or its scenarios. If its owner wants any other text retained,
   reconcile that text into canonical first without reviving the stale delta
   or scenarios. Verify every guarantee from it that is still wanted is
   already present in canonical or owned by a named successor, then verify the
   owner-approved deletion of its active change directory without a spec sync.
2. For `separate-relay-event-ownership`, compare every delta body and every
   scenario across all of its capabilities with canonical. Its owner may
   approve `openspec archive separate-relay-event-ownership --skip-specs` only
   after all of that text is already canonical. If the owner wants any delta
   text retained, reconcile it into canonical first, then repeat the complete
   body-and-scenario comparison before the owner-approved `--skip-specs`
   archive and its verification.
3. Treat the canonical state produced by those retirements as this change's
   baseline. If retained sibling text changes any canonical requirement this
   delta modifies, refresh this change's delta and revalidate it before either
   implementation or archival.
4. Finally verify canonical `openspec/specs/relay-access/spec.md` against this
   refreshed delta: it must still hold every inherited scenario name and
   guarantee (URL-sharing, non-demand, explicit connection, construction
   operation, observation-survives-release, and shutdown).

There is no symmetric retirement path: it would add the superseded
`relay-state-without-demand` scenarios back to canonical. This change may
archive only after the evidence above is complete.

### 3. The sender-first AUTH defect is a real, narrowly scoped fix — `on_ok` needs none
`auth_wanted`'s main-connection branch currently reads:
```
Conn::Main => sender.or_else(|| reads.then_some(self.required_account).flatten()),
```
It must become exactly:
```
Conn::Main => self.required_account.or(sender),
```
For a required-account relay, that account is the main connection's required
identity outright. With no required account, the existing `sender` choice is
unchanged and remains available for ordinary send-only AUTH; sender-first
selection has never been gated on reads.

This is a one-line replacement in an existing match arm; it does not
change `RelayPool`, `SubscribeOptions`, or any type signature. The regression
test in tasks.md exercises exactly the scenario in proposal.md's Why: a
`.requiring_account(bob)` relay with a pending Carol send on Main.

**`on_ok` is deliberately left unchanged.** An earlier draft of this change
proposed also hardening `on_ok`'s reuse check —
```
let on_main = match main_auth {
    0 => main_challenge,
    1 => main_required == Some(author),
    _ => false,
};
```
— so the `0` arm (main connection has not yet started authenticating) would
also require `author == self.required_account`. Tracing the actual call
site disproves that this arm is reachable for a required-account relay once
the `auth_wanted` fix above lands: `run_session`
(`crates/fava-relay/src/relay.rs:1930`-`1993`) processes exactly one inbound
frame per iteration, and — before it can read the *next* inbound frame — it
first drains outbound frames and, if `authenticating.is_none()`, calls
`auth_wanted` again in that same synchronous step (no `.await` in between).
Once `auth_wanted` selects the required account before `sender`, it resolves
the required-account identity the first time it runs after a challenge is set:
`current.auth` moves from `Auth::None` to `Auth::Running` synchronously,
inside the same iteration that received the challenge, before any later
inbound frame — including an `OK false auth-required:` for a pending
send — can be processed. So by the time `on_ok` ever runs for a
required-account main connection with a challenge present, `main_auth` is
already `1` or `2`, never `0`; the `0` arm is dead code for this case. The
existing `main_auth == 1` and (via the fallthrough to `main_account !=
Some(author)`) `main_auth == 2` handling already route a non-matching
author's refused send to their own connection correctly — this is
pre-existing, correct behavior this change does not touch. Carol's send is
therefore never moved merely because it is pending; it moves only once the
relay actually refuses it with `OK false auth-required:` after Bob has
authenticated, provided Carol is still eligible under the existing send-auth
rules. An author already declined instead has the send end. The regression
test asserts the eligible sequence (see tasks.md 1.2).

### 4. AUTH behavior is scoped to what is actually waiting
"REQs and counts waiting on that connection end with the relay's message"
means precisely: a REQ or count whose `awaiting_auth` was set by an actual
`auth-required:` refusal (`take_waiting` only collects entries where
`awaiting_auth.take()` returns `Some`). A REQ or count that has not been
refused — because the relay never sent it an `auth-required:` message, or
because it has not been asked yet — is not "waiting" and is not touched by a
decline, a signing failure, or a substitution attempt on that connection.
The ADDED requirement's scenarios make this explicit rather than leaving
"waiting" ambiguous with "open."

Three cases needed a task each, since none of them already has a test that
exercises the required-account path specifically:
- Decline: covered by the existing `declined_required_read_auth_closes_the_waiting_req`.
- Unsignable: the policy names the required account but the signer cannot
  produce that account's AUTH event (`authentication.signer.sign(...)`
  returns `Err`, same as a wrong-signer key gap in
  `a_send_is_refused_with_the_relays_message_when_auth_cannot_be_done`, but
  that existing test only covers the plain-send path, not a required-account
  REQ/count). This is Pablo's unsignable case and gets its own task and test.
- Substitution: the policy resolves a different account than required. The
  existing mock `Policy` (`Policy(Option<PublicKey>)`) always honors
  `challenge.required_account` when set, so it cannot produce this case; the
  test needs a policy that ignores `required_account` and always names a
  fixed, different account. It must assert no `OutboundFrame::Auth` is
  written at all for that attempt, not merely none naming the substituted
  account, since the claim is that no authentication happens, not that a
  wrong one is filtered.

Counts are not left as an untested claim: one new test drives a COUNT (not
only a REQ) into the waiting state on a required-account connection and
confirms it ends the same way. "Wrong-author signer" (the signer returning an
`Event` whose `pubkey` does not match the requested account — the
`authentication signer returned an invalid NIP-42 event` guard at line
807-814) is a different, orthogonal failure about a malformed signer
response, not about account substitution; it is not covered by this change
and is not claimed as covered.

Every failure-path test uses two non-merging REQs, A and B, and an explicitly
controllable pending operation. Queue A's `auth-required:` refusal, then send
and observe EOSE for B *before* releasing the operation. That EOSE is the
actor checkpoint proving the refusal has been processed while B remains open;
it avoids racing immediate mock completion against inbound refusal. Release
the operation to decline, to name a substituted account, or to fail signing;
assert A closes with the relay's message; then send and observe another valid
B response afterward. The decline and substitution cases hold a policy future
pending; the unsignable case holds the signer's result pending after the policy
has named the required account. A REQ frame itself yields no events, so the
proof uses EOSE (or another valid response), not mere frame observation.

### 5. Same-account sharing has a positive frame proof
The `fava-subscriptions` test drives two `subscribe_with` calls with
`SubscribeOptions { on_relays: {one URL}, account: Some(alice), routing:
false, ..Default::default() }` using two filters that cannot merge under the
"REQs combine only while they wait to be sent" requirement (different `kind`
and different `authors` sets, for example a text-note filter for Alice and a
metadata filter for Bob). Using `network(...)` /
`ChannelTransport` / `connect(&mut net.control)` / `written(&mut connection)`
(the harness already in `crates/fava-subscriptions/tests/stream.rs`, e.g. the
`connect_requested_relays` helper's pattern):
1. Subscribe twice with `account: Some(alice)` and the two non-merging
   filters, then observe the first connection.
2. Assert `written(&mut connection)` yields both distinct REQ frames on that
   first connection, one per filter.

That positive frame observation is the complete same-account proof.

The different-account and no-account-vs-account cases use the same harness
but assert two separate `connect()` events instead.

## Risks / Trade-offs

[Risk] The `auth_wanted` fix changes behavior for any relay built with
`.requiring_account(...)` that also carries sends from other authors, which
today would (incorrectly) let such a send briefly claim the main identity.
→ Mitigation: this is exactly the behavior the no-substitution requirement
already promises callers via `scoped-fava-defaults` (archived); no caller
can be relying on the buggy sender-first behavior without already violating
that promise. The regression test pins the corrected behavior. `on_ok` is
unchanged (see Decision 3), so this fix has no effect on already-refused
sends.

[Risk] The wire-level test may be harder to keep deterministic than the
existing pool-level test, since `fava-subscriptions` batches REQs behind a
5ms pending window and real `tokio::time` I/O.
→ Mitigation: choosing filters that differ in two set fields keeps them out
of the pending-merge path entirely (see Decision 5). The sharing proof is both
REQs observed written on the first connection.

[Risk] An unordered normal archive can conflict with canonical and fail later,
leaving retirement unresolved.
→ Mitigation: Decision 2 requires owner-approved asymmetric reconciliation
and verified, ordered `--skip-specs` retirement before this change can archive.
