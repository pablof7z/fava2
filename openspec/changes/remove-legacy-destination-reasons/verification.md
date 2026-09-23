# Verification

Date: 2026-09-23

Base revision: `1b8adc3c47305ce00c6db3b1d37d98226e5c8d50` (`feat: unify event observation level`)

## Result

`separate-relay-event-ownership` already replaced the destination/delivery codec
with `destinations: Vec<String>` (URLs only) and `answers: Vec<WireAnswer>`
(`{relay, answer}`, `answer` being the relay's exact `Sent` value). No
`WireDestination`, `DestinationReason`, `WireDelivery`, or `AcquiredDestination`
type remains anywhere in `crates` or `examples`
(`git grep -n 'DestinationReason\|WireDestination\|WireDelivery\|AcquiredDestination' -- crates examples` empty).
`WireState`/`WirePublication`/`WireAnswer` are `#[serde(deny_unknown_fields)]`,
so any stored field this codec does not declare — including a router-reason
field from an earlier layout — fails to decode rather than being silently
accepted; opening such a former layout leaves the stored bytes unmodified,
proven by a new byte-level fixture test reconstructing the exact pre-change
`WireDestination { relay: String, reasons: Vec<u8> }` shape (recovered from
`git show 5eb8bfb:crates/fava-publications/src/lib.rs`) and asserting refusal
without mutation.

Two pre-existing tests that referenced router-reason vocabulary without
testing it were corrected rather than left as false assurance:

- `fava-publications-redb`'s `previous_delivery_layout_is_refused_without_modification`
  and siblings already proved former-layout refusal generically; a new
  `reason_bearing_destination_layout_is_refused_without_modification` adds the
  specific reason-bearing case the proposal and tasks name.
- `fava-publications`' `publication_storage_omits_router_policy_metadata`
  called `.get("reasons")` on a JSON array element that is always a plain
  string in the current codec, so the assertion was vacuously true regardless
  of content. It now asserts the encoded destination is exactly the relay URL
  string and that the full encoded document contains no `"reasons"` bytes.
- `route_acquires_reasons_before_acceptance_and_keeps_one_delivery_per_relay`
  was renamed to `route_acquires_destinations_before_acceptance_and_keeps_one_answer_per_relay`:
  it exercises route/destination/answer behavior and named no reason or
  delivery concept that still exists.

`docs/architecture/publications.md` and `docs/architecture/routing.md` already
state that router identity and destination reasons are not publication state;
no doc edit was needed.

## Required gates

The commands below were run from the repository root on the final source.

| Command | Result |
| :-- | :-- |
| `tools/cargow fmt --all -- --check` | pass |
| `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | pass |
| `tools/cargow nextest run --workspace --all-targets --locked --offline` | pass; 513/513, 12 skipped (ignored performance tests) |
| `tools/cargow test --workspace --doc --locked --offline` | pass |
| `tools/check-build-parity.sh` | pass; 23 production crates, 9 E2E apps, fixture inputs |
| `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | pass; 46/46 targets |
| `openspec validate remove-legacy-destination-reasons --strict` | pass |
| `git diff --check` | pass |

Fixture binaries (`//:nostr-rs-relay`, `//:verse-groups-relay`,
`//examples/crates/e2e-support:nip01-wire`) were built and their absolute
paths exported per `docs/testing.md` before the workspace nextest run.

## Evidence searches

```text
git grep -n "DestinationReason\|WireDestination\|WireDelivery\|AcquiredDestination" -- crates examples   # empty
grep -rn -i "reason" --include="*.rs" crates/fava-publications crates/fava-publications-redb crates/fava/src examples   # only WebSocket/CLOSED/NIP-11/error "reason" strings and this change's own test names/asserts
grep -rn -i "destination.*reason\|reason.*destination" docs/   # only publications.md's existing "are not publication state" statement
```

## Files changed

- `crates/fava-publications-redb/src/lib.rs`: added
  `reason_bearing_destination_layout_is_refused_without_modification`.
- `crates/fava-publications/src/lib.rs`: strengthened
  `publication_storage_omits_router_policy_metadata` to assert a real
  destination shape and byte-level absence of `"reasons"`; renamed
  `route_acquires_reasons_before_acceptance_and_keeps_one_delivery_per_relay`.
- `openspec/changes/remove-legacy-destination-reasons/tasks.md`: marked 1.1-1.3 complete.
