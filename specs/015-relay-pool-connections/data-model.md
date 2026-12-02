# Data Model: Single-Socket `Relay` & Multi-`Relay` Pool Selection

**Feature**: `015-relay-pool-connections`
**Date**: 2026-12-02

## 1. `fava-relay` Entities (Strictly 1 Socket per `Relay`)

### `RelayAuthState`

Exposed via `Relay::authentication(&self) -> Live<RelayAuthState>`:

| Variant | Meaning |
|---|---|
| `Unauthenticated` | Default on creation and after any transport disconnect. |
| `Requested` | Relay challenged this socket; awaiting policy decision. |
| `Authenticating(PublicKey)` | Signing or awaiting relay `OK` for `PublicKey`. |
| `Authenticated(PublicKey)` | Socket authenticated as `PublicKey`. |
| `Rejected(String)` | Policy declined, signing failed, or relay answered `OK false`. |

### `RelayAccountMatch`

Returned by `Relay::account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch`:

| Variant | Condition |
|---|---|
| `ExactAccount` | `account == Some(x)` and socket is `Authenticating(x)` or `Authenticated(x)`. |
| `Unattributed` | Socket is not attributed to any account (`Unauthenticated`, `Requested`, or non-terminal `Rejected` where `account` is not declined). |
| `Incompatible` | Socket is `Authenticating(y)` / `Authenticated(y)` where `y != x` (or `account == None`), or socket is terminal relay-rejected / already declined for `account`. |

### Additions to `fava-relay::Inner`

| Field | Type | Role |
|---|---|---|
| `authentication` | `Value<RelayAuthState>` | Public single-socket live auth status; resets to `Unauthenticated` on disconnect. |

Existing fields (`active_transport`, `pending`, `requests`, `connection`, `connect_error`, `subscriptions`, `document`) stay single-socket with zero multi-slot machinery.

### Idle Check

- `Relay::is_idle(&self) -> bool`: `true` when `pending` has no active sends and `requests` has no active demands.

## 2. `fava-relay-pools` Entities

### `FavaRelayPools` (`Inner`)

Replaces `relays: Value<Arc<RelayMap>>` (`BTreeMap<RelayUrl, Relay>`) with:

| Field | Type | Role |
|---|---|---|
| `transport` | `Arc<dyn Transport>` | Transport passed to created `Relay`s. |
| `input` | `EventInput` | Event ingestion sink passed to created `Relay`s. |
| `req_debounce` | `Duration` | Debounce passed to created `Relay`s. |
| `by_url` | `Mutex<BTreeMap<RelayUrl, Vec<Relay>>>` | Authoritative per-URL list of pooled `Relay`s (each list has ≥ 1 entry once created). |
| `relays` | `Value<Arc<[Relay]>>` | Public live flat snapshot ordered by `(url, creation_order)`. |

## 3. State Transitions & Selection Flow

### Pool Lookup (`FavaRelayPools::relay(url, account)`)

```mermaid
flowchart LR
    A["pool.relay(url, account)"] --> B["Lock by_url for url"]
    B --> C["Prune extra Disconnected + is_idle() Relays (keep >= 1)"]
    C --> D{"Any Relay returns ExactAccount?"}
    D -->|Yes| E["Return that Relay"]
    D -->|No| F{"Any Relay returns Unattributed?"}
    F -->|Yes| G["Return shared unauthenticated Relay"]
    F -->|No| H["Create new unauthenticated Relay, append, publish relays()"]
```

### Multi-Account Lifecycle on One URL

```mermaid
stateDiagram-v2
    [*] --> SingleUnauth: 1..N accounts look up url (all share Relay #1)
    SingleUnauth --> BobAuthed: Relay #1 authenticates in place as Bob
    BobAuthed --> BobAuthed: Bob looks up url (reuses Relay #1); Alice existing REQs keep running
    BobAuthed --> SplitSockets: Alice looks up url -> pool spawns Relay #2 (Unauthenticated)
    SplitSockets --> SplitSockets: Charlie or anonymous looks up url (reuses Relay #2)
    SplitSockets --> SingleRetained: Extra socket goes Disconnected + idle -> pruned on next lookup (keeps >= 1)
```

## 4. Downstream Plumbing

- **`fava-subscriptions`**: `RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync`; `refresh()` passes `scope.session().map(Session::public_key)`.
- **`fava-publications`**: `start_delivery` `relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static`; `start_sends()` passes `record.session`.
- **`fava`**: `Fava::new` wires both closures to `relays.relay(url, account)`.
- **`examples/fava-repl`**: `Native::RelayList(Arc<[Relay]>)` replaces `Native::RelayMap(Arc<RelayMap>)`; watches `Relay::authentication()` alongside `connection()`, `connect_error()`, and `subscriptions()`.
