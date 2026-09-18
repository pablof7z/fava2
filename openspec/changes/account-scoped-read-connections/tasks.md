## 1. fava-relay: fix the sender-first AUTH identity defect

- [x] 1.1 In `crates/fava-relay/src/relay.rs`, replace `auth_wanted`'s
  main-connection arm (line ~1472) exactly with
  `Conn::Main => self.required_account.or(sender)`. This gives a required
  account priority while preserving the existing sender-first ordinary
  send-only AUTH behavior; sender selection is not gated on reads. Do not
  change `on_ok` (see design.md Decision 3 and `run_session`).
- [x] 1.2 In `crates/fava-relay/src/tests.rs`, add a regression test (e.g.
  `required_account_relay_does_not_let_a_pending_send_win_main_auth`) next to
  `required_read_account_is_passed_to_policy_and_signer`: build a relay via
  `Relay::with_authentication(...).requiring_account(bob.public_key())` with
  a `Signer` holding keys for both Bob and Carol; open a REQ (`relay.req(...)`);
  call `relay.send(carol_event)` so Carol's send queues on `Conn::Main` (per
  `add_send`'s default). Drive the exact sequence:
  1. Assert Carol's EVENT is initially written on Main.
  2. Send `InboundFrame::Auth { challenge }` on Main and assert the next
     `OutboundFrame::Auth` names Bob (`auth.pubkey == bob.public_key()`), not
     Carol.
  3. Send `InboundFrame::Ok { event_id: <bob auth id>, accepted: true, .. }`
     so Main reaches `Auth::Done(bob)`, then account for the resumed REQ
     written again on Main.
  4. At that actor checkpoint, establish that no author connection was
     requested.
  5. Inject `InboundFrame::Ok { event_id: carol_event.id, accepted: false,
     message: Some("auth-required: ...".into()) }`. Assert Carol's EVENT is
     resent on `Conn::Author(carol)` and is not written again on Main after
     that refusal. Do not claim Carol's EVENT was never written on Main.
  Verify with `tools/cargow nextest run -p fava-relay --locked --offline`.

## 2. fava-relay: substitution, unsignable, count, and open-REQ coverage

- [x] 2.1 In `crates/fava-relay/src/tests.rs`, add a mock policy that ignores
  `challenge.required_account` and always resolves
  `Authenticate { account: <fixed account> }` (the existing `Policy` mock
  always honors `required_account` when set, so it cannot exercise this
  case). Add a test (e.g. `required_account_policy_naming_another_account`)
  that builds a relay via `.requiring_account(bob.public_key())` with this
  policy resolving to Alice through a controllable pending policy future. Use
  two filters that cannot merge to open REQs A and B. Queue A's
  `auth-required:` refusal; while the policy remains pending, send and
  observe EOSE for B. That actor checkpoint proves A's refusal was processed
  and B is open before failure. Release the policy to name Alice. Verify no
  `OutboundFrame::Auth` is written at all for that attempt (not merely none
  naming Alice), A ends the same way
  `declined_required_read_auth_closes_the_waiting_req` does (`Closed` with
  the relay's message), then send and observe a second valid B response to
  prove B remains open. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.
- [x] 2.2 Add a test for Pablo's unsignable case (e.g.
  `required_account_unsignable_closes_the_waiting_req`): a relay via
  `.requiring_account(bob.public_key())` with a policy that names Bob (the
  existing `Policy` mock does this whenever `required_account` is `Some(_)`)
  but a controllable signer whose pending result fails for Bob, so
  `authenticate`'s `.sign(...).await?` fails only when the test releases it.
  Use two non-merging REQs A and B: queue A's `auth-required:` refusal, send
  and observe EOSE for B before releasing the signer failure, assert no AUTH
  is written and A ends with `Closed` and the relay's message, then send and
  observe another valid B response. This proves the same isolated waiting
  path as decline rather than racing immediate signing failure against the
  refusal. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.
- [x] 2.3 Add one test where a COUNT (not a REQ) is the waiting operation on
  a required-account connection — reuse the decline case from
  `declined_required_read_auth_closes_the_waiting_req` but drive it via
  `relay.count(filters)` instead of `relay.req(...)`, asserting the count's
  future resolves to `Err` with the relay's message. This closes the "REQs
  and counts" claim in the spec text so it is not asserted about counts
  without a test. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.
- [x] 2.4 Add a test proving a REQ that has not been refused with an
  `auth-required:` message stays open across a decline elsewhere on the same
  required-account connection (e.g.
  `unrefused_req_stays_open_after_declined_required_auth`). Use a controllable
  pending policy future and two non-merging REQs A and B. Queue A's
  `auth-required:` refusal while B remains unrefused; before releasing the
  decline, send and observe EOSE for B as the actor checkpoint that A's
  refusal was processed. Release decline, assert A yields `Closed`, then send
  and observe another valid B response. A REQ frame itself yields no events;
  this must be an EOSE or other valid response, not frame observation. This
  closes the "a challenge... does not end open reads" scenario so it is not
  an untested claim. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.

## 3. fava-subscriptions: wire-level connection separation and sharing

- [x] 3.1 In `crates/fava-subscriptions/tests/stream.rs`, using the existing
  `network`/`ChannelTransport`/`connect`/`written` harness (see
  `connect_requested_relays` for the pattern of driving multiple connections
  and `on_relays` for building `SubscribeOptions`), add a test that opens two
  subscriptions on one relay URL with `SubscribeOptions { on_relays: {url},
  account: Some(alice.public_key()), routing: false, ..Default::default() }`
  and `account: Some(bob.public_key())` respectively, and asserts two
  independent `connect(&mut net.control)` resolutions occur for that one URL
  (two physical connections, not one shared).
- [x] 3.2 Extend the same test module with `account: None` vs.
  `account: Some(alice.public_key())` on one URL, asserting they also open
  two separate connections.
- [x] 3.3 Add a same-account sharing case: two subscriptions both with
  `account: Some(alice.public_key())` on one URL, using two filters that
  differ in both kind and authors set (for example a text-note filter for
  Alice and a metadata filter for Bob) so they cannot merge under the
  pending-REQ-union rule. On the first connection, assert `written(&mut
  connection)` yields both distinct REQ frames, one per filter.
- [x] 3.4 Verify completion by running
  `tools/cargow nextest run -p fava-subscriptions --locked --offline` and
  confirming all three cases pass.

## 4. Documentation

- [x] 4.1 In `crates/fava-relay/src/relay.rs`, update the doc comment on
  `auth_wanted` to state the `required_account.or(sender)` priority: a
  required-account Main answers as that account; otherwise a pending sender
  still provides ordinary send-only AUTH, and reads matter only when neither
  supplies an identity.
- [x] 4.2 Update the AUTH descriptions at the top of
  `crates/fava-relay/README.md`, `docs/architecture/authentication.md`,
  `docs/architecture/relays.md`, `docs/architecture/README.md`, and
  `docs/architecture/resource-demand.md` with the required-account priority
  and ordinary send-only behavior.
- [x] 4.3 Update `docs/architecture/authentication.md`'s "As whom" wording
  within the broader documentation pass to include the no-substitution outcome
  (a policy or signer naming a different account is treated as a decline).
- [x] 4.4 Update `crates/fava-relay-pools/README.md`, which currently says
  the pool retains "exactly one retained `Relay` per URL," to describe
  `(URL, required account)` identity instead, while preserving the existing
  URL-only wording about the construction closure itself (`RelayPool::new`'s
  closure still receives only the URL; the pool applies the required account
  to the result — see design.md Decision 1).
- [x] 4.5 Update `openspec/specs/relay-access/spec.md`'s Purpose statement
  ("holding the handle is the demand for that relay's connection"), which
  already contradicts the current "Connection use is the demand for a relay"
  requirement text (merely holding SHALL NOT demand a connection) independent
  of this change. Correct it as part of this change's canonical sync, since
  this change is already touching that requirement.
- [x] 4.6 Update `docs/architecture/API.md`, root `SPEC.md`, and
  `docs/architecture/publications.md` in the same documentation pass so none
  retains URL-only relay identity or permits required-account AUTH to
  substitute a policy, signer, or pending sender's different account. State
  `(URL, required account)` pooling identity, URL-only construction, and the
  no-substitution failure outcome consistently with the canonical
  `relay-access` requirement.

## 5. Close the loop

- [x] 5.1 Run
  `tools/cargow nextest run -p fava-relay -p fava-relay-pools -p fava-subscriptions --locked --offline`
  and confirm every existing test (including
  `required_accounts_have_distinct_stable_relay_identities`,
  `required_read_account_is_passed_to_policy_and_signer`,
  `declined_required_read_auth_closes_the_waiting_req`,
  `subscription_context_participates_in_sharing`) still passes alongside the
  new tests.
- [x] 5.2 Run the repository's complete gate set from `docs/testing.md`, in
  order:
  ```sh
  tools/cargow fetch --locked
  tools/bazelw build //:nostr-rs-relay //:verse-groups-relay \
    //examples/crates/e2e-support:nip01-wire
  # export FAVA_E2E_ORDINARY_RELAY_BIN, FAVA_E2E_GROUP_RELAY_BIN,
  # FAVA_E2E_NIP01_WIRE_BIN per docs/testing.md; unset FAVA_TEST_RELAY_URL
  # FAVA_READ_RELAY
  tools/cargow nextest run --workspace --all-targets --locked --offline
  tools/cargow test --workspace --doc --locked --offline
  tools/cargow fmt --all -- --check
  tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings
  tools/check-build-parity.sh
  tools/bazelw test //:all --nocache_test_results --repository_disable_download
  ```
  Report any pre-existing failure separately from a regression introduced by
  this change.
- [x] 5.3 Before archive, complete design.md Decision 2's
  asymmetric retirement gate. `relay-state-without-demand`'s owner explicitly
  acknowledged its MODIFIED delta as superseded, named
  `relay-req-current-state` and `subscription-demand-composition` as the
  successors for remaining work, and approved deletion without syncing the
  stale delta. A complete audit of `separate-relay-event-ownership` found all
  17 operations and 40 scenarios already canonical; after no owner appeared,
  ownership was adopted solely for its verified `openspec archive
  separate-relay-event-ownership --skip-specs` retirement. Neither retirement
  changed canonical requirements. Strict validation confirms this delta still
  preserves every inherited scenario name and guarantee it modifies.
- [x] 5.4 Run `openspec validate account-scoped-read-connections --strict`
  and resolve any reported issues before this change is handed off for
  implementation.
