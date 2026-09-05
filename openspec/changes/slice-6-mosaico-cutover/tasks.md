All implementation tasks run in the Mosaico worktree at `/Users/pablofernandez/Work/mosaico`. Only tasks 8.3 and 8.4 touch Fava2.

## 1. Triage the Partially Executed Cutover

- [ ] 1.1 Record the Mosaico HEAD, the full dirty file list and the Fava2 revision being built against in a Slice 6 evidence record; verify the record names `e397bbc0` or its successor and does not claim any dirty file as completed work.
- [ ] 1.2 Read the two aborted attempts at `mosaico-cargo-local-cutover-aborted` and `mosaico-tmp-cutover-aborted` and write down what stopped each; verify the evidence record names the blocking cause of each or states that it could not be determined.
- [ ] 1.3 Triage every dirty file into keep, redo or revert; verify each of the roughly 200 paths appears in exactly one bucket with a one-line reason.
- [ ] 1.4 Commit the keep set on its own and revert the rest; verify `cargo check --locked --all-targets` result is recorded for that base commit, whether it passes or names exactly which retired call sites still fail.

## 2. Singular Relay Configuration

- [ ] 2.1 Replace the `relays` collection and `indexerRelay` field with one singular `relay` in the configuration model and parser; verify a config carrying either retired field fails startup with an explicit error and no fallback key is read.
- [ ] 2.2 Point group, profile and every other read and publication at that one configured relay; verify no call site derives a relay from anything but the configuration value.
- [ ] 2.3 Extend `mosaico setup --relay` to rewrite an existing installation's retired fields once; verify a fixture config carrying `relays` plus `indexerRelay` is rewritten to the singular field and a second run leaves it unchanged.
- [ ] 2.4 Update the configuration tests and fixtures to the singular field; verify `just test-unit` passes for the configuration module.

## 3. Assemble One Fava2 Engine

- [ ] 3.1 Assemble one engine in `FavaHost` with `MemoryEventStore`, `fava-publications-redb`, the local signers for each configured session and backend account, and the decline authentication policy; verify a daemon start test observes exactly one engine and no router construction.
- [ ] 3.2 Remove the `AppRelayRouter` assembly and the separate profile indexer join; verify no router or indexer type is constructed anywhere in the daemon start path.
- [ ] 3.3 Add the durable publication store to `daemon reset-state` containment; verify a reset removes `publications.redb` and leaves a separately archived legacy store untouched.
- [ ] 3.4 Confirm the always-decline policy reaches the relay; verify a fixture relay challenge results in no `AUTH` frame and stops only the exact work that challenge blocked.

## 4. Retained Handles Replace the Observation Bridge

- [ ] 4.1 Hold the product's retained `Subscription` handles on `FavaHost` and expose them to readers; verify each handle is opened once at assembly and lives for the daemon rather than for a request.
- [ ] 4.2 Convert every product reader to read one complete current snapshot from a retained handle; verify each converted reader has no remaining reference to the drained-snapshot mirror types.
- [ ] 4.3 Convert the demux worker to reread complete snapshots and decide one-time effects from the existing durable arrival and inbox claims; verify a restart test performs each unclaimed effect exactly once and skips every claimed one.
- [ ] 4.4 Prove no relay-derived state is written to `state.db`; verify a test inspects the schema and finds no groups, profiles, statuses, messages or reactions table fed from a relay.
- [ ] 4.5 Prove wakes carry no state; verify a test coalescing several engine changes into one wake observes the latest complete current state with nothing missed.

## 5. Move NIP-29 Ownership to the Package

- [ ] 5.1 Replace Mosaico's group identity, queries, state projection and management construction with `fava-simple-groups`; verify no product-local NIP-29 query or builder remains.
- [ ] 5.2 Delete the special kind-9007 subgroup construction in favor of the settled kind-9002 parent/child shape; verify a subgroup test produces the settled shape.
- [ ] 5.3 Keep the profile, status, chat, reaction, attachment and lifecycle codecs in Mosaico; verify `just test-local-nip29` passes with the product codecs unchanged.

## 6. Account-Selected, Durably Accepted Publication

- [ ] 6.1 Route every publication through `with_account` naming its exact session or backend account; verify a concurrent two-session test signs each event with its own account and leaves the current account unchanged.
- [ ] 6.2 Return from a publication call only after durable acceptance; verify a restart immediately after acceptance resumes the same publication with the same identity.
- [ ] 6.3 Rewrite acknowledgement RPCs to await the fixed publication's `is_terminal()` level and report success only from `all_destinations_accepted()` or an exact `DeliveryState::Accepted`; verify tests cover accept, refuse, silence, a result naming another relay and a result naming another event id.
- [ ] 6.4 Move BUD-11 upload authorization to direct signing; verify signing an authorization creates no publication, accepted event or relay work.
- [ ] 6.5 Prove a dropped handle does not cancel durable work; verify a test drops the returned handle and observes the publication still reach its destination.

## 7. Publications Failure Ends the Daemon

- [ ] 7.1 Observe `PublicationsCondition` as a level in the daemon and exit with the exact storage error on `Failed`; verify a fault-injecting fixture with an isolated redb file observes explicit termination rather than a crash or a retry.
- [ ] 7.2 Read the owner condition before terminality in every publication waiter; verify a request waiting when the store fails returns the failure instead of hanging.
- [ ] 7.3 Refuse new publications once the owner has failed; verify a request issued after failure is refused with that failure and accepts no new intent.
- [ ] 7.4 Prove recovery is reconstruction; verify a restart resumes only durable publications and that an indeterminate acceptance is decided by reopening plus lookup, covering both the present and absent outcomes.

## 8. Delete the Retired Paths and Close the Gate

- [ ] 8.1 Extend `scripts/check_fava_only_vocabulary.sh` with `AppRelayRouter`, `indexerRelay`, `indexer_relay`, `RowTransition`, `RecentRows` and `SubEffect`, plus a pattern for the retired `Observation` type narrow enough to exclude ordinary prose and unrelated identifiers; verify the gate fails and its output enumerates the remaining call sites.
- [ ] 8.2 Delete the bridge modules, router and indexer configuration, terminal-receipt helpers and every test whose only purpose was the retired API; verify `just vocabulary-check` passes and `just loc-check` shows the line count fall.
- [ ] 8.3 Update the Mosaico architecture documents in this same change; verify they describe retained handles, one relay and the decline policy with no observation-bridge or router vocabulary.
- [ ] 8.4 Correct `docs/architecture/mvp-plan.md` in Fava2, which currently describes this cutover in the past tense; verify its cutover state matches what the completed slice actually proves.
- [ ] 8.5 Run the full gate — `cargo check --locked --all-targets`, `just fmt-check`, `just lint`, `just loc-check`, `just vocabulary-check`, `just test-unit`, `just test-hermetic-integration`, `just test-local-relay`, `just test-local-nip29`, `just test-behavior-contracts` — and record each result; verify every command passes.
- [ ] 8.6 Complete the evidence record; verify it names the exact Fava2 revision built against, states that the single-pinned-source obligation is deliberately unmet because Fava2 has no git remote, and claims no proof for authentication, routing or durable Events.
