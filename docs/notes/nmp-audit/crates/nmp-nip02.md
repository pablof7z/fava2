[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip02`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nip02` (672 prod LOC + 1,702 LOC shared engine/grammar materializer) |
| **`fava2` counterparts** | `fava-follows` (205 prod LOC incl. UniFFI/Swift), `fava-nip51` (194 LOC) |
| **Verdict** | `fava2` vastly simpler & composable; 2 open owner calls in [Decisions](../decisions.md) |

## Contents
- [Side-by-Side](#side-by-side)
- [Owner Decisions](#owner-decisions)
- [Where `fava2` Is Strictly Better](#where-fava2-is-strictly-better)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)
- [Verification Notes](#verification-notes)

---

## Side-by-Side

| Dimension | `nmp-nip02` | `fava-follows` |
|---|---|---|
| **Startup wiring** | Must pass `follow_capability()` into `Engine::new_with_capabilities` (`writes.rs:45-47`); omission breaks cold-start open | Zero registration (`docs/specs/protocols.md:1110-1112` A22) |
| **Reactive read** | `current_account_demand()` hardcoded to `ActivePubkey` + unprojected `Demand`; 420-LOC `FollowObservation` `Condvar` pump (`observe.rs:197-390`) | 3-line `FavaFollows::follows(authors: impl Values<PublicKey>) -> LiveQuery<PublicKey>` (`crates/fava-follows/src/lib.rs:28-33`); arbitrary composition |
| **Pure read** | `follows(&Row, target)` (`writes.rs:198-205`) — **bug: never checks `kind == 3`** | `followed_keys(&Event) -> Vec<PublicKey>` (`lib.rs:69-75`): checks `kind == 3`, canonical lowercase hex check (`lib.rs:163-170`) |
| **Write path** | `set_following(&Engine, &FollowWrites, target, change)` — single target, reads `engine.session()`, 34-byte op codec, durable rebase | Pure `FollowList(fava_nip51::List)` `Draft` (`lib.rs:104-159`): batches `.follow()`/`.unfollow()`, published via `fava.publish(list)` |
| **`created_at`** | Engine stamps `max(clock, source + 1, prior + 1)` (`replaceable_operation.rs:681-690`) | `EventBuilder::from(&event)` clears `created_at`; `finalize` uses `Timestamp::now()` (`fava-event-builder/src/lib.rs:290-299, 512`) |
| **Swift / UniFFI** | `follow` / `unfollow` / `observeFollowing` via `nmp-ffi` | Read-only `fava.follows(_:)` (`uniffi.rs:1-22`, `swift/FavaFollows.swift:1-9`); write pending (`swift-bindings.md:649-653` #8) |

---

## Owner Decisions

### 1. Monotonic `created_at` floor for replaceable/addressable drafts — [Decisions](../decisions.md)
- **Bug confirmed:** `FollowList::from(&event)` -> `EventBuilder::from(&event)` (`crates/fava-event-builder/src/lib.rs:290-299`) clears `created_at`; `finalize` stamps `Timestamp::now()` (`:512`). Because `EventRank::newer_than` (`crates/fava-event-model/src/lib.rs:119-122`) tie-breaks same-second versions by lower `EventId`, rapid same-second edits lose ~50% of the time and edits over positive cross-device clock skew lose 100%. (`examples/fava-repl/showcase/replaceable-update/replaceable-update.fava:53` had to stamp `.created_at(1700000001)` manually.)
- **Spec status:** User floated `best-known version + 1` generically across all replaceable kinds (`17539/transcript^12930`); `131/transcript^841` left it pending; `docs/specs/protocols.md:1009-1012` (A5) later withdrew the `fava-follows`-only stamp.
- **Candidate shape:** Enforce `max(now, latest.created_at + 1)` generically in `fava-publications` when `created_at.is_none()` and `event.coordinate().is_some()` (or guarded `min_created_at` floor when `source.pubkey == author` and kind stays replaceable/addressable), leaving explicit caller timestamps untouched.

### 2. One-call `fava.follow(key)` / `unfollow(key)` + Swift write projection + cold-start wipe guard — [Decisions](../decisions.md)
- **Gap confirmed:** `crates/fava-follows/src/lib.rs:13-33, 104-159` and `uniffi.rs:1-22` expose only `FollowList` (Rust) and read-only `follows()` (Rust + Swift). Requested verbatim in `docs/specs/protocols.md:19-23, 135-144` and tracked pending at `docs/specs/swift-bindings.md:649-653, 1388-1389` (#8).
- **Cold-start wipe hazard:** Because rebasing is out of scope (`docs/specs/protocols.md:1015` A5), calling `FollowList::new().follow(bob)` before an existing remote kind-3 arrives permanently overwrites the user's contact list (`48994/transcript^218`). Also watch `.with_session(other)` order if a convenience wrapper returns `PublishBuilder`. Needs owner convergence on unloaded-cache behavior before building.

---

## Where `fava2` Is Strictly Better

- **3-line composable `LiveQuery<PublicKey>`:** `fava.follows(authors)` accepts `fava.current_pubkey()`, fixed keys, or nested queries (`fava.follows(fava.follows(me))`), plugs directly into `Filter::authors`, and eliminates `nmp-canary`'s per-button OS thread (`nmp-canary/src/people.rs:35-49`) and manual `Selector::Tag("p")`.
- **Zero startup registration:** Cannot brick cold-start store open when a binary drops a protocol crate.
- **Construct-first `Draft`:** Batches multiple edits into one event, supports custom tags/timestamps/sessions/relays via `fava.publish(list)`.
- **Kind-checked pure read:** `followed_keys` checks `event.kind == KIND_CONTACT_LIST` (`lib.rs:69-75`), fixing `nmp_nip02::follows`'s missing kind check (`nmp-canary/src/people.rs:232-237`).

---

## Deliberately Rejected / Superseded

| NMP Mechanism | Ruling / Evidence |
|---|---|
| `FollowMaterializer`, 34-byte op codec, durable rebasing | Killed (`10090/transcript^3`, `1153/transcript^5617`, `docs/specs/protocols.md:509-518, 1015` A5). |
| `Engine::new_with_capabilities` / `follow_capability()` registration | Rejected (`1911/transcript^4634`, `docs/specs/boundaries.md:481, 495`, `docs/specs/protocols.md` A22). |
| `FollowObservation`, `FollowSnapshot`, `FollowAvailability`, `LatestSlot`, `Evidence` | Replaced by `LiveQuery` + `ValueSubscription::requests()` (`docs/specs/protocols.md:479, 499, 878-885`). |
| `FollowActionFailure` & protocol reading `engine.session()` | Rejected (`docs/specs/protocols.md:135-137, 475-478, 749-752`). |
| `nmp-nip02` crate name & per-crate tag-edit duplication | Superseded by `fava-follows` + shared `fava-nip51` (`docs/specs/protocols.md:185`, `docs/specs/nip51.md:52-77`). |

---

## Verification Notes

- **Provenance correction applied ([Verification](../verification.md)):** Earlier engine audit misattributed `17539/transcript^13196` (*"best-known version + 1"*) to the user; `digdig` confirms the speaker was `"agent"`. The real user turn is `17539/transcript^12930`, and `docs/specs/protocols.md:1009-1012` (A5) withdrew the `fava-follows`-only stamp — so this is an owner reconciliation call, not an uncontested bug fix.
