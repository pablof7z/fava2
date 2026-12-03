# Data Model: `fava-publications` & `fava-publications-store-json`

All publication record types remain owned exclusively by `fava-publications` (`crates/fava-publications/src/lib.rs`). `fava-publications-store-json` serializes `PublicationRecord` directly without an intermediate wrapper schema.

## `PublicationRecord`

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct PublicationRecord {
    pub id: PublicationId,
    pub event: Arc<Event>,
    pub session: Option<PublicKey>,
    pub targets: BTreeSet<RelayUrl>,
    pub answers: BTreeMap<RelayUrl, RelayAnswer>,
    pub gave_up: BTreeSet<RelayUrl>,
    pub routing_finished: bool,
    pub stopped: bool,
}
```

### Field Semantics & Separation of Concerns

| Field | Fact Owned | Mutation Rules |
|---|---|---|
| `targets` | Every relay intended to receive the event (`on_relays` / exclusive set + routed additions). | Grow-only; never shrinks. |
| `answers` | Each relay's **first factual response** (`RelayAnswer::Accepted` or `RelayAnswer::Refused`). | First answer wins; never fabricated on local give-up. |
| `gave_up` | Target relays where local delivery gave up after >= 20 connection attempts once another relay had `Accepted`. | Inserted on `SendResult::GaveUp` (unless already in `answers`); removed if a late factual answer is subsequently recorded in `answers`. |
| `routing_finished` | Whether routing can still add new relays to `targets`. | `false -> true` once (or `true` at admission for exclusive scopes). |
| `stopped` | Whether the app explicitly halted delivery via `stop(id)`. | `false -> true` once. |

### Derived Methods on `PublicationRecord`

```rust
impl PublicationRecord {
    /// Target relays still awaiting delivery or a factual answer:
    /// `targets` minus `answers` keys and minus `gave_up`.
    pub fn unanswered_relays(&self) -> impl Iterator<Item = &RelayUrl> {
        self.targets
            .iter()
            .filter(|relay| !self.answers.contains_key(*relay) && !self.gave_up.contains(*relay))
    }

    /// Whether delivery has ended: explicitly stopped, or signed with routing finished and
    /// every target either answered or given up on.
    pub fn is_terminal(&self) -> bool {
        self.stopped
            || (self.event.sig.is_some()
                && self.routing_finished
                && self.unanswered_relays().next().is_none())
    }

    /// Relays whose factual answer is `Accepted` (unaffected by `gave_up`).
    pub fn accepted_relays(&self) -> BTreeSet<RelayUrl> { /* unchanged */ }

    /// Each relay of this publication once, in relay order, with its factual answer or give-up flag.
    pub fn deliveries(&self) -> Vec<RelayDelivery> {
        let relays: BTreeSet<&RelayUrl> = self
            .targets
            .iter()
            .chain(self.answers.keys())
            .chain(self.gave_up.iter())
            .collect();
        relays
            .into_iter()
            .map(|relay| {
                let answer = self.answers.get(relay).cloned();
                let gave_up = answer.is_none() && self.gave_up.contains(relay);
                RelayDelivery {
                    relay: relay.clone(),
                    answer,
                    gave_up,
                }
            })
            .collect()
    }
}
```

### State Transition Table for a Single Target Relay `R`

| Current State of `R` | Event | Next State of `R` | Emits Event? | Updates Intended Relays? |
|---|---|---|---|---|
| Pending (`R ∈ targets`, `R ∉ answers`, `R ∉ gave_up`) | `SendOutcome::Accepted` / `answer(Accepted)` | `R ∈ answers(Accepted)` | Yes | Yes (removes `R`) |
| Pending | `SendOutcome::Refused` / `answer(Refused)` | `R ∈ answers(Refused)` | No | Yes (removes `R`) |
| Pending | `SendResult::GaveUp` (>= 20 attempts & accepted elsewhere) | `R ∈ gave_up` | No | Yes (removes `R`) |
| Gave up (`R ∈ gave_up`, `R ∉ answers`) | Late `SendOutcome::Accepted` / `answer(Accepted)` | `R ∈ answers(Accepted)`, `R ∉ gave_up` | Yes | No (already absent) |
| Gave up | Late `SendOutcome::Refused` / `answer(Refused)` | `R ∈ answers(Refused)`, `R ∉ gave_up` | No | No (already absent) |
| Answered (`R ∈ answers`) | Any later `answer` or `GaveUp` | Unchanged (first factual answer kept) | No | No |

### Terminality & Persistence Policy Matrix

| Condition | `is_terminal()` | `JsonPublicationStore::save()` | `MemoryPublicationStore::save()` |
|---|---|---|---|
| Unsigned, unstopped | `false` | Atomic write `<id>.json` | Upsert in map |
| Signed, `routing_finished == false`, unstopped | `false` | Atomic write `<id>.json` | Upsert in map |
| Signed, `routing_finished == true`, `unanswered_relays()` non-empty | `false` | Atomic write `<id>.json` | Upsert in map |
| Signed, `routing_finished == true`, every target in `answers ∪ gave_up` | `true` | Delete `<id>.json` (`NotFound` -> `Ok`) | Upsert in map (retained per README contract) |
| `stopped == true` | `true` | Delete `<id>.json` (`NotFound` -> `Ok`) | Upsert in map (retained per README contract) |

## `RelayDelivery`

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayDelivery {
    pub relay: RelayUrl,
    pub answer: Option<RelayAnswer>,
    pub gave_up: bool,
}

impl RelayDelivery {
    /// What to tell the user: the answer as `RelayAnswer` displays it, `gave up`, or `waiting`.
    pub fn status(&self) -> String {
        match &self.answer {
            Some(answer) => answer.to_string(),
            None if self.gave_up => "gave up".to_owned(),
            None => "waiting".to_owned(),
        }
    }
}
```

### UniFFI Projection (`crates/fava-publications/src/uniffi.rs`)

- `DeliveryToRelay { relay: RelayUrl, status: String }` stays structurally unchanged; `status` automatically carries `"gave up"` via `delivery.status()`.
- `PublicationRecord` exposes `#[uniffi::method(name = "gaveUpRelays")] fn uniffi_gave_up_relays(&self) -> Vec<RelayUrl>` alongside `acceptedRelays()` and `unansweredRelays()`.

## On-Disk File Layout (`fava-publications-store-json`)

| File Pattern | Owner / Role | Behavior in `load()` |
|---|---|---|
| `<directory>/<32-hex-id>.json` | Committed non-terminal `PublicationRecord` JSON | Parsed; if valid, returned in `Vec<PublicationRecord>`; if corrupt/unreadable, skipped so startup still loads valid records. |
| `<directory>/<32-hex-id>.json.<pid>.<seq>.tmp` | In-flight atomic write staging file before `fs::rename` | Ignored automatically by `.extension() == Some("json")`. |

## Runtime Ownership & Drop Teardown Model (`fava-publications`)

```rust
#[derive(Clone)]
pub struct FavaPublications {
    inner: Arc<Inner>,
}

struct Inner {
    store: Arc<dyn PublicationStore>,
    records: Mutex<BTreeMap<PublicationId, Value<PublicationState>>>,
    emitted: Mutex<Option<EventCallback>>,
    stopped: Mutex<Option<EventStopCallback>>,
    intended: Mutex<Option<EventIntentionCallback>>,
    delivery: Mutex<Option<Delivery>>,
    running: Mutex<BTreeMap<PublicationId, CancellationToken>>,
    signers: Mutex<BTreeMap<PublicationId, Arc<dyn Signer>>>,
    bound_signers: Mutex<BTreeMap<PublicKey, Arc<dyn Signer>>>,
    shutdown: CancellationToken,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}
```

### Reference Ownership Graph

| Participant | Reference Held | Dropped When |
|---|---|---|
| `Fava` / external callers | `FavaPublications` (`Arc<Inner>`) | Caller drops `Fava` and all external `FavaPublications` clones (`Inner::drop` fires synchronously). |
| Spawned delivery task (`deliver`) | `Weak<Inner>` + child `CancellationToken` (`shutdown.child_token()`) | Task wakes on `biased;` `cancellation.cancelled()` (or finishes normally) and exits. |
| `signed_event()` future | `Weak<Inner>` + `Arc<Event>` + transient `Arc<dyn Signer>` / `SignerFuture` | Dropped synchronously when `deliver()` exits on cancellation or completion; never holds `Arc<Inner>` across `.await`. |
| `DeliveryGuard` | `Weak<Inner>` + `PublicationId` | Dropped on normal exit, cancellation, or unwind; `upgrade()` returns `None` (no-op) after `Inner::drop`. |
| `Delivery` (`FavaRouting`, `relay_for`) | Owned by `Inner::delivery`; cloned transiently only during synchronous route-open / `start_sends` steps | Dropped with `Inner` (and never held across `.await` in delivery tasks). |
| Active `Route`, `SendHandle` (`sends` `JoinSet`), `SendReply` (`replies` `JoinSet`) | Owned by `deliver()` task | Aborted (`sends.abort_all()`, `replies.abort_all()`) and dropped when `deliver()` exits on cancellation. |
| External `Live<PublicationState>` handles | `fava-live` subscriber to `Value<PublicationState>` (no `Arc<Inner>`) | Continues serving its last snapshot and sees `changed().await` close once `Inner::records` drops. |

### Explicit `stop(id)` vs Drop-Triggered Teardown (`Inner::drop`)

| Aspect | Explicit `FavaPublications::stop(id)` | Drop-Triggered Teardown (`Inner::drop`) |
|---|---|---|
| Token cancelled | Only `id`'s child `CancellationToken` | Parent `Inner::shutdown` (cancels all child tokens) |
| Other active publications | Unaffected | All active delivery tasks cancelled |
| `PublicationRecord.stopped` | Set to `true` | Unchanged (`false` remains `false`) |
| `PublicationStore::save()` | Called with terminal record | **Not called** |
| `<id>.json` in `JsonPublicationStore` | Deleted | **Preserved intact on disk** |
| Callbacks (`on_stop`, `on_event`, `on_intended_relays`) | Updated / `on_stop` fired when last unfinished intent for event stops | **None invoked** |
| `DeliveryGuard::drop` | Upgrades `Inner`, calls `finish_delivery(id)` (clears `running` & `signers`, no re-resume since `stopped == true`) | `Weak::upgrade()` returns `None` (no-op) |
| Reopening against same `JsonPublicationStore` | Publication does not reload | Unfinished publications reload and resume delivery normally |
